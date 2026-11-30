//! Text on the video: a port of `src/lib/effects/text/pixi.ts`.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use screenforge_core::project::Project;
use serde_json::Value;

use crate::ink::{Bitmap, Layer, css};
use crate::layout::Rect;
use crate::motion::clamp;
use crate::scene::color;
use crate::text::{Face, Pen, width};

struct Clip {
    id: String,
    start: f64,
    end: f64,
    settings: Value,
}

impl Clip {
    fn number(&self, key: &str, fallback: f64) -> f64 {
        self.settings[key].as_f64().unwrap_or(fallback)
    }

    fn word(&self, key: &str) -> &str {
        self.settings[key].as_str().unwrap_or_default()
    }

    /// How solid it is as it comes and goes.
    fn alpha(&self, t: f64) -> f64 {
        let part = |animation: &str, time: f64, length: &str| {
            if matches!(self.word(animation), "none" | "") {
                1.0
            } else {
                (time / self.number(length, 0.3).max(0.001)).min(1.0)
            }
        };
        part("animationIn", t - self.start, "animationInDuration").min(part(
            "animationOut",
            self.end - t,
            "animationOutDuration",
        ))
    }

    /// How far below its place it is.
    fn slide(&self, alpha: f64, scale: f64) -> f64 {
        let kinds = [self.word("animationIn"), self.word("animationOut")];
        let direction = if kinds.contains(&"slide-up") {
            1.0
        } else if kinds.contains(&"slide-down") {
            -1.0
        } else {
            0.0
        };
        direction * (1.0 - alpha) * 20.0 * scale
    }
}

pub struct TextClips {
    clips: Vec<Clip>,
    content: Rect,
    pen: Option<Pen>,
    drawn: HashMap<String, (Arc<Bitmap>, (f64, f64))>,
}

impl TextClips {
    /// None when there are none.
    pub fn read(project: &Project, content: Rect) -> Option<Self> {
        let clips: Vec<_> = project
            .text_clips
            .iter()
            .filter_map(|clip| serde_json::to_value(clip).ok())
            .filter_map(|settings| {
                Some(Clip {
                    id: settings["id"].as_str()?.to_owned(),
                    start: settings["start"].as_f64()?,
                    end: settings["end"].as_f64()?,
                    settings,
                })
            })
            .collect();
        (!clips.is_empty()).then(|| Self {
            clips,
            content,
            pen: None,
            drawn: HashMap::new(),
        })
    }

    /// What shows at a moment of the video.
    pub fn at(&mut self, t: f64) -> Result<Vec<Layer>> {
        let scale = self.content.height / 1080.0;
        let mut layers = Vec::new();
        for clip in &self.clips {
            if t < clip.start || t > clip.end {
                continue;
            }
            let alpha = clip.alpha(t);
            if alpha <= 0.0 {
                continue;
            }
            if !self.drawn.contains_key(&clip.id) {
                let pen = self.pen.get_or_insert_with(Pen::new);
                let drawn = draw(clip, self.content, pen)?;
                self.drawn.insert(clip.id.clone(), drawn);
            }
            let (picture, corner) = &self.drawn[&clip.id];
            let at = (corner.0, corner.1 + clip.slide(alpha, scale));
            layers.push(Layer::at(picture, at, 1.0).faded(alpha));
        }
        Ok(layers)
    }
}

/// Words on lines no wider than `room`, where they fit at all.
fn wrap(text: &str, room: f64, mut measure: impl FnMut(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && measure(&longer) > room {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    lines
}

/// The clip's picture, and where its corner goes.
fn draw(clip: &Clip, content: Rect, pen: &mut Pen) -> Result<(Arc<Bitmap>, (f64, f64))> {
    let scale = content.height / 1080.0;
    let size = (clip.number("fontSize", 48.0) * scale).round().max(1.0);
    let face = Face {
        family: clip.word("fontFamily").to_owned(),
        weight: if clip.settings["bold"] == true {
            700
        } else {
            400
        },
        italic: clip.settings["italic"] == true,
    };
    let room = clip.number("width", 0.3) * content.width;
    let line_height = (size * 1.35).round();
    let lines: Vec<_> = wrap(clip.word("content"), room, |text| {
        width(&pen.shape(text, &face, size as f32))
    })
    .iter()
    .map(|line| pen.shape(line, &face, size as f32))
    .collect();
    let text_height = line_height * lines.len() as f64;

    let pad = (clip.number("backgroundPadding", 0.0) * scale).round();
    let radius = (clip.number("backgroundRadius", 0.0) * scale).round();
    let box_w = room + pad * 2.0;
    let box_h = clip.settings["height"]
        .as_f64()
        .map_or(text_height + pad * 2.0, |height| height * content.height);
    let inner = box_h - pad * 2.0;
    let below = match clip.word("verticalAlign") {
        "middle" => (inner - text_height) / 2.0,
        "bottom" => inner - text_height,
        _ => 0.0,
    };

    // Letters may reach past the box, and lines that do not fit go on below it.
    let margin = size.ceil();
    let top = (-pad).min(below) - margin;
    let bottom = (box_h - pad).max(below + text_height) + margin;
    let wide = lines.iter().map(width).fold(room, f64::max);
    let left = -pad - margin - (wide - room);
    let right = room + pad + margin + (wide - room);
    let origin = (
        content.x + clip.number("x", 0.0) * content.width,
        content.y + clip.number("y", 0.0) * content.height,
    );
    // The picture begins on a whole canvas pixel, so its letters are as sharp as they were drawn.
    let corner = ((origin.0 + left).floor(), (origin.1 + top).floor());
    let (dx, dy) = (origin.0 - corner.0, origin.1 - corner.1);
    let pixels = (
        (right - left).ceil() as u32 + 1,
        (bottom - top).ceil() as u32 + 1,
    );
    let [r, g, b] = color(clip.word("color"));
    let alpha = (clip.number("colorOpacity", 100.0) / 100.0) as f32;
    let start = |line: f64| match clip.word("align") {
        "center" => (room - line) / 2.0,
        "right" => room - line,
        _ => 0.0,
    };
    let mut drawing = format!(
        "<rect x='{}' y='{}' width='{box_w}' height='{box_h}' rx='{radius}' fill='{}' \
         fill-opacity='{}'/>",
        dx - pad,
        dy - pad,
        css(color(clip.word("backgroundColor"))),
        clamp(clip.number("backgroundOpacity", 0.0) / 100.0, 0.0, 1.0),
    );
    if clip.settings["underline"] == true {
        let thick = (size * 0.07).round().max(1.0);
        for (index, line) in lines.iter().enumerate() {
            drawing.push_str(&format!(
                "<rect x='{}' y='{}' width='{}' height='{thick}' fill='{}' fill-opacity='{alpha}'/>",
                dx + start(width(line)),
                dy + below + index as f64 * line_height + size + 1.0,
                width(line),
                css([r, g, b]),
            ));
        }
    }
    let view = [0.0, 0.0, f64::from(pixels.0), f64::from(pixels.1)];
    let mut picture = Bitmap::of_svg(&drawing, view, pixels)?;
    let (up, down) = pen.reach(&face, size as f32);
    let ink = [r * alpha, g * alpha, b * alpha, alpha];
    for (index, line) in lines.iter().enumerate() {
        let baseline =
            dy + below + index as f64 * line_height + (line_height - up - down) / 2.0 + up;
        let at = ((dx + start(width(line))) as f32, baseline as f32);
        pen.ink(line, at, ink, &mut picture);
    }
    Ok((Arc::new(picture), corner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CONTENT: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1080.0,
    };

    fn clips(extra: Value) -> TextClips {
        let mut clip = json!({
            "id": "t", "start": 1, "end": 3, "content": "Hello", "x": 0.1, "y": 0.2, "width": 0.5,
            "fontFamily": "sans-serif", "fontSize": 40, "bold": false, "italic": false,
            "underline": false, "align": "left", "verticalAlign": "top", "color": "#ff0000",
            "colorOpacity": 100, "backgroundEnabled": true, "backgroundColor": "#0000ff",
            "backgroundOpacity": 100, "backgroundRadius": 0, "backgroundPadding": 10,
            "animationIn": "none", "animationInDuration": 0.5, "animationOut": "none",
            "animationOutDuration": 0.5
        });
        for (key, value) in extra.as_object().unwrap() {
            clip[key] = value.clone();
        }
        let project = json!({ "id": "p", "name": "p", "textClips": [clip],
            "result": { "filePath": "/a", "duration": 9.0 } });
        TextClips::read(&serde_json::from_value(project).unwrap(), CONTENT).unwrap()
    }

    /// The area of the picture that is of a color, on the canvas: left, top, right, bottom.
    fn area(layer: &Layer, is: impl Fn([u8; 4]) -> bool) -> [f64; 4] {
        let picture = &layer.picture;
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (index, pixel) in picture.pixels.as_chunks::<4>().0.iter().enumerate() {
            if is(*pixel) {
                let x = f64::from(index as u32 % picture.width) + layer.place[0][2];
                let y = f64::from(index as u32 / picture.width) + layer.place[1][2];
                out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
            }
        }
        out
    }

    const BLUE: fn([u8; 4]) -> bool = |p| p == [0, 0, 255, 255];
    const RED: fn([u8; 4]) -> bool = |p| p[0] > 200 && p[2] < 60;

    #[test]
    fn it_is_drawn_in_its_box() {
        let mut clips = clips(json!({}));
        assert!(clips.at(0.5).unwrap().is_empty());
        let layers = clips.at(2.0).unwrap();
        let box_ = area(&layers[0], BLUE);
        assert_eq!([box_[0], box_[1], box_[2]], [90.0, 206.0, 609.0]);
        // A line of 54 and the padding.
        assert_eq!(box_[3] - box_[1] + 1.0, 74.0);
        let letters = area(&layers[0], RED);
        assert!(letters[0] >= 100.0 && letters[0] < 108.0, "{letters:?}");
        assert!(letters[1] > 216.0 && letters[3] < 270.0, "{letters:?}");
    }

    #[test]
    fn alignment_moves_the_letters() {
        let letters = |extra| area(&clips(extra).at(2.0).unwrap()[0], RED);
        let left = letters(json!({}));
        let right = letters(json!({ "align": "right" }));
        let center = letters(json!({ "align": "center" }));
        assert!(right[2] > 590.0 && right[2] < 602.0, "{right:?}");
        let middle = (center[0] + center[2]) / 2.0;
        assert!((middle - 350.0).abs() < 4.0, "{center:?}");
        assert!(left[0] < center[0] && center[0] < right[0]);
        let low = letters(json!({ "height": 0.5, "verticalAlign": "bottom" }));
        assert!(low[1] > 650.0, "{low:?}");
    }

    #[test]
    fn long_text_wraps() {
        let mut measured = |text: &str| text.len() as f64;
        assert_eq!(
            wrap("one two three", 8.0, &mut measured),
            ["one two", "three"]
        );
        assert_eq!(wrap("a\nb", 8.0, &mut measured), ["a", "b"]);
        // One too long stands alone.
        assert_eq!(
            wrap("a verylongword b", 5.0, &mut measured),
            ["a", "verylongword", "b"]
        );
    }

    #[test]
    fn it_fades_and_slides() {
        let mut clips = clips(json!({ "animationIn": "slide-up", "animationOut": "fade" }));
        let half = clips.at(1.25).unwrap();
        let whole = clips.at(2.0).unwrap();
        assert!((half[0].alpha - 0.5).abs() < 1e-9 && whole[0].alpha == 1.0);
        assert!((half[0].place[1][2] - whole[0].place[1][2] - 10.0).abs() < 1e-9);
        assert!((clips.at(2.75).unwrap()[0].alpha - 0.5).abs() < 1e-9);
    }
}
