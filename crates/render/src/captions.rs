//! Captions burned into the picture: a port of `src/lib/effects/captions/pixi.ts`.
//!
//! A line's letters are drawn once on the CPU, white on nothing. Each frame the GPU colors them by
//! word, so following the voice costs no text work.

use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
    Wrap, fontdb,
};
use screenforge_core::project::Project;
use serde_json::Value;

use crate::layout::Rect;
use crate::scene::color;

/// A line's letters and the pill behind them, in canvas pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA.
    pub pixels: Vec<u8>,
    pub pill: Option<Pill>,
    /// From where to where each word is, within the picture.
    pub words: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pill {
    pub area: Rect,
    pub radius: f64,
    /// Premultiplied.
    pub color: [f32; 4],
}

/// What a frame shows: a line, and the premultiplied color of each of its words.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub picture: Arc<Picture>,
    pub colors: Vec<[f32; 4]>,
}

struct Line {
    start: f64,
    end: f64,
    words: Vec<(String, f64, f64)>,
}

struct Look {
    family: String,
    scale: f64,
    bold: bool,
    italic: bool,
    text: [f32; 3],
    highlight: [f32; 3],
    opacity: f32,
    pill: Option<([f32; 3], f32, f64)>,
    position: String,
}

pub struct Captions {
    lines: Vec<Line>,
    look: Look,
    /// Where the picture's content is on the canvas.
    content: Rect,
    pen: Option<Pen>,
    drawn: Option<(usize, Arc<Picture>)>,
}

/// The machine's fonts. Finding them takes a moment, so it waits for the first line.
struct Pen {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Captions {
    /// None when the project shows none.
    pub fn read(project: &Project, content: Rect) -> Option<Self> {
        let settings = project.settings("captions")?;
        if settings["captionsEnabled"] != true {
            return None;
        }
        let mut lines: Vec<_> = settings["segments"]
            .as_array()?
            .iter()
            .filter_map(Line::read)
            .collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort_by(|a, b| a.start.total_cmp(&b.start));
        let text =
            |key: &str, fallback: &str| settings[key].as_str().unwrap_or(fallback).to_owned();
        let number = |key: &str, fallback: f64| settings[key].as_f64().unwrap_or(fallback);
        Some(Self {
            lines,
            look: Look {
                family: text("fontFamily", "system-ui"),
                scale: number("fontScale", 1.0),
                bold: settings["bold"] != false,
                italic: settings["italic"] == true,
                text: color(&text("textColor", "#ffffff")),
                highlight: color(&text("highlightColor", "#ffffff")),
                opacity: (number("textOpacity", 100.0) / 100.0) as f32,
                pill: (settings["backgroundEnabled"] != false).then(|| {
                    (
                        color(&text("backgroundColor", "#0a0a0c")),
                        (number("backgroundOpacity", 60.0) / 100.0) as f32,
                        number("backgroundRadius", 30.0),
                    )
                }),
                position: text("position", "bottom"),
            },
            content,
            pen: None,
            drawn: None,
        })
    }

    /// What shows at a moment of the recording.
    pub fn at(&mut self, time: f64) -> Option<Shown> {
        // The one that began last and has not ended.
        let next = self.lines.partition_point(|line| line.start <= time);
        let index = next
            .checked_sub(1)
            .filter(|index| time <= self.lines[*index].end)?;
        let picture = match &self.drawn {
            Some((drawn, picture)) if *drawn == index => Arc::clone(picture),
            _ => {
                let pen = self.pen.get_or_insert_with(Pen::new);
                let picture = Arc::new(pen.draw(&self.lines[index], &self.look, self.content));
                self.drawn = Some((index, Arc::clone(&picture)));
                picture
            }
        };
        Some(Shown {
            colors: self.look.colors(&self.lines[index], time),
            picture,
        })
    }
}

impl Line {
    fn read(value: &Value) -> Option<Self> {
        let words: Vec<_> = value["words"]
            .as_array()?
            .iter()
            .filter_map(|word| {
                Some((
                    word["word"].as_str()?.to_owned(),
                    word["start"].as_f64()?,
                    word["end"].as_f64()?,
                ))
            })
            .collect();
        (!words.is_empty()).then_some(Self {
            start: value["start"].as_f64()?,
            end: value["end"].as_f64()?,
            words,
        })
    }
}

impl Look {
    /// The word being said is highlighted, and those after it are faint.
    fn colors(&self, line: &Line, time: f64) -> Vec<[f32; 4]> {
        let said = line
            .words
            .iter()
            .position(|(_, start, end)| time >= *start && time <= *end);
        (0..line.words.len())
            .map(|index| {
                let ([r, g, b], alpha) = match said {
                    Some(said) if index == said => (self.highlight, self.opacity),
                    Some(said) if index > said => (self.text, self.opacity * 0.4),
                    _ => (self.text, self.opacity),
                };
                [r * alpha, g * alpha, b * alpha, alpha]
            })
            .collect()
    }
}

/// Letters reach past the boxes they are measured by.
const MARGIN: i32 = 8;

/// Far more than any screen is wide, and within every GPU's limit.
const WIDEST: i32 = 8192;

impl Pen {
    fn new() -> Self {
        let mut fonts = FontSystem::new();
        // The desktop's own font, which is what the editor's pages draw `system-ui` with.
        let found = std::process::Command::new("fc-match")
            .args(["-f", "%{family[0]}", "system-ui"])
            .output();
        if let Ok(found) = found
            && let Ok(name) = String::from_utf8(found.stdout)
            && !name.is_empty()
        {
            fonts.db_mut().set_sans_serif_family(name);
        }
        Self {
            fonts,
            cache: SwashCache::new(),
        }
    }

    fn draw(&mut self, line: &Line, look: &Look, content: Rect) -> Picture {
        let size = ((content.height * 0.045).clamp(22.0, 64.0) * look.scale).round();
        let (pad_x, pad_y) = ((size * 0.8).round(), (size * 0.45).round());
        let bottom = (content.height * 0.07).round();

        let last = line.words.len() - 1;
        let shaped: Vec<_> = line
            .words
            .iter()
            .enumerate()
            .map(|(index, (word, _, _))| {
                // All but the last carry the space after them.
                let word = if index == last {
                    word.clone()
                } else {
                    format!("{word} ")
                };
                self.shape(&word, look, size as f32)
            })
            .collect();
        let widths: Vec<f64> = shaped.iter().map(width).collect();
        let total: f64 = widths.iter().sum();

        let box_w = total + pad_x * 2.0;
        let box_h = (size * 1.4).round() + pad_y * 2.0;
        let box_x = content.x + (content.width - box_w) / 2.0;
        let box_y = content.y
            + match look.position.as_str() {
                "top" => bottom,
                "center" => (content.height - box_h) / 2.0,
                _ => content.height - box_h - bottom,
            };

        // The editor centers a box as tall as these letters, so the baseline follows from them.
        let (ascent, descent) = self.reach(look, size as f32);
        let baseline = box_y + box_h / 2.0 + (ascent - descent) / 2.0;
        let left = box_x + pad_x;
        let (x, y) = (
            left.floor() as i32 - MARGIN,
            (baseline - size * 1.2).floor() as i32,
        );
        let (width, height) = (
            (total.ceil() as i32 + 2 * MARGIN + 1).min(WIDEST),
            (size * 1.8).ceil() as i32,
        );
        let mut picture = Picture {
            x,
            y,
            width: width as u32,
            height: height as u32,
            pixels: vec![0; (width * height * 4) as usize],
            pill: look.pill.map(|([r, g, b], alpha, radius)| Pill {
                area: Rect {
                    x: box_x,
                    y: box_y,
                    width: box_w,
                    height: box_h,
                },
                radius: radius.min(box_h / 2.0),
                color: [r * alpha, g * alpha, b * alpha, alpha],
            }),
            words: Vec::with_capacity(shaped.len()),
        };
        let mut at = left - f64::from(x);
        for (buffer, word_width) in shaped.iter().zip(&widths) {
            let pen = (at as f32, (baseline - f64::from(y)) as f32);
            self.ink(buffer, pen, &mut picture);
            picture.words.push((at, at + word_width));
            at += word_width;
        }
        // The first and last word keep what reaches out of them.
        if let Some(first) = picture.words.first_mut() {
            first.0 = 0.0;
        }
        if let Some(last) = picture.words.last_mut() {
            last.1 = f64::from(picture.width);
        }
        picture
    }

    fn shape(&mut self, text: &str, look: &Look, size: f32) -> Buffer {
        let family = match look.family.as_str() {
            "monospace" | "ui-monospace" => Family::Monospace,
            "serif" | "ui-serif" => Family::Serif,
            "system-ui" | "ui-sans-serif" | "sans-serif" => Family::SansSerif,
            name => Family::Name(name),
        };
        let weight = if look.bold {
            Weight(600)
        } else {
            Weight::NORMAL
        };
        let style = if look.italic {
            Style::Italic
        } else {
            Style::Normal
        };
        // The closest the machine has, as CSS picks it. Shaping by itself would sooner change the
        // font than its weight.
        let found = self.fonts.db().query(&fontdb::Query {
            families: &[family, Family::SansSerif],
            weight,
            stretch: fontdb::Stretch::Normal,
            style,
        });
        let face = found.and_then(|id| self.fonts.db().face(id)).cloned();
        let Some((face, name)) = face.and_then(|face| {
            let name = face.families.first()?.0.clone();
            Some((face, name))
        }) else {
            return self.shape_with(text, &Attrs::new().weight(weight).style(style), size);
        };
        let closest = Attrs::new()
            .family(Family::Name(&name))
            .stretch(face.stretch)
            .style(face.style);
        // A variable font lists one weight and has them all.
        let wanted = self.shape_with(text, &closest.clone().weight(weight), size);
        let same = wanted
            .layout_runs()
            .flat_map(|run| run.glyphs)
            .next()
            .and_then(|glyph| self.fonts.db().face(glyph.font_id))
            .is_some_and(|used| used.families.iter().any(|(used, _)| *used == name));
        if same {
            return wanted;
        }
        self.shape_with(text, &closest.weight(face.weight), size)
    }

    fn shape_with(&mut self, text: &str, attrs: &Attrs, size: f32) -> Buffer {
        let size = size.max(1.0);
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_text(text, attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    /// How far a font's letters reach over and under the baseline, as Pixi measures it.
    fn reach(&mut self, look: &Look, size: f32) -> (f64, f64) {
        let buffer = self.shape("|ÉqÅM", look, size);
        let (mut up, mut down) = (0, 0);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
                if let Some(image) = self.cache.get_image(&mut self.fonts, key) {
                    up = up.max(image.placement.top);
                    down = down.max(image.placement.height as i32 - image.placement.top);
                }
            }
        }
        (f64::from(up), f64::from(down))
    }

    /// Draws shaped text with its baseline starting at `pen`.
    fn ink(&mut self, buffer: &Buffer, pen: (f32, f32), picture: &mut Picture) {
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical(pen, 1.0);
                let Some(image) = self.cache.get_image(&mut self.fonts, physical.cache_key) else {
                    continue;
                };
                let place = image.placement;
                let (left, top) = (physical.x + place.left, physical.y - place.top);
                let channels = match image.content {
                    SwashContent::Mask => 1,
                    _ => 4,
                };
                for (index, texel) in image.data.chunks_exact(channels).enumerate() {
                    let index = index as i32;
                    let x = left + index % place.width as i32;
                    let y = top + index / place.width as i32;
                    if x < 0 || y < 0 || x >= picture.width as i32 || y >= picture.height as i32 {
                        continue;
                    }
                    // White, to be colored by word. Emoji come with colors of their own.
                    let over = match texel {
                        [alpha] => [*alpha; 4],
                        [r, g, b, alpha] => {
                            let times =
                                |value: &u8| (u16::from(*value) * u16::from(*alpha) / 255) as u8;
                            [times(r), times(g), times(b), *alpha]
                        }
                        _ => continue,
                    };
                    let at = ((y * picture.width as i32 + x) * 4) as usize;
                    for (under, over_value) in picture.pixels[at..at + 4].iter_mut().zip(over) {
                        let left = u16::from(*under) * u16::from(255 - over[3]) / 255;
                        *under = (u16::from(over_value) + left).min(255) as u8;
                    }
                }
            }
        }
    }
}

fn width(buffer: &Buffer) -> f64 {
    buffer
        .layout_runs()
        .flat_map(|run| run.glyphs)
        .map(|glyph| f64::from(glyph.w))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1280.0,
        height: 720.0,
    };

    fn captions(extra: Value) -> Option<Captions> {
        let mut settings = json!({ "captionsEnabled": true, "segments": [
            { "start": 1.0, "end": 3.0, "text": "Hello there", "words": [
                { "word": "Hello", "start": 1.0, "end": 1.5 },
                { "word": "there", "start": 2.0, "end": 2.5 }] },
            { "start": 4.0, "end": 5.0, "text": "Bye", "words": [
                { "word": "Bye", "start": 4.0, "end": 5.0 }] },
        ] });
        for (key, value) in extra.as_object().unwrap() {
            settings[key] = value.clone();
        }
        let project = json!({ "id": "p", "name": "p", "result": { "filePath": "/a", "duration": 9.0 },
            "captions": settings });
        Captions::read(&serde_json::from_value(project).unwrap(), SCREEN)
    }

    #[test]
    fn a_line_shows_while_it_is_said() {
        let mut captions = captions(json!({})).unwrap();
        let shows = |captions: &mut Captions, time| captions.at(time).map(|s| s.colors.len());
        assert_eq!(shows(&mut captions, 0.9), None);
        assert_eq!(shows(&mut captions, 1.0), Some(2));
        assert_eq!(shows(&mut captions, 3.0), Some(2));
        assert_eq!(shows(&mut captions, 3.5), None);
        assert_eq!(shows(&mut captions, 4.5), Some(1));
    }

    #[test]
    fn projects_without_captions_have_none() {
        assert!(captions(json!({ "captionsEnabled": false })).is_none());
        assert!(captions(json!({ "segments": [] })).is_none());
        assert!(captions(json!({ "segments": [{ "start": 0, "end": 1, "words": [] }] })).is_none());
    }

    #[test]
    fn words_are_colored_by_whether_they_were_said() {
        let mut captions = captions(json!({
            "textColor": "#ffffff", "highlightColor": "#ff0000", "textOpacity": 50
        }))
        .unwrap();
        let mut at = |time| captions.at(time).unwrap().colors;
        assert_eq!(at(1.2), [[0.5, 0.0, 0.0, 0.5], [0.2, 0.2, 0.2, 0.2]]);
        // Between words both are plain.
        assert_eq!(at(1.7), [[0.5; 4], [0.5; 4]]);
        assert_eq!(at(2.2), [[0.5; 4], [0.5, 0.0, 0.0, 0.5]]);
    }

    #[test]
    fn the_pill_is_where_the_editor_puts_it() {
        let place = |position: &str| {
            let mut captions = captions(json!({ "position": position })).unwrap();
            captions.at(1.0).unwrap().picture.pill.unwrap()
        };
        // 4.5% of 720 is a size of 32: 45 for the letters and 14 over and under them.
        let pill = place("bottom");
        assert_eq!((pill.area.height, pill.radius), (73.0, 30.0));
        assert_eq!(pill.area.y, 720.0 - 73.0 - 50.0);
        assert!((pill.area.x + pill.area.width / 2.0 - 640.0).abs() < 1e-9);
        assert_eq!(place("top").area.y, 50.0);
        assert_eq!(place("center").area.y, 323.5);
    }

    #[test]
    fn letters_are_drawn_inside_the_pill_and_words_share_them_out() {
        let mut captions = captions(json!({})).unwrap();
        let picture = captions.at(1.0).unwrap().picture;
        if picture.pixels.iter().all(|byte| *byte == 0) {
            // A machine without fonts has nothing to draw with.
            eprintln!("SKIPPED: no fonts");
            return;
        }
        let pill = picture.pill.unwrap().area;
        for (index, pixel) in picture.pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] > 0 {
                let x = f64::from(picture.x) + (index as u32 % picture.width) as f64;
                let y = f64::from(picture.y) + (index as u32 / picture.width) as f64;
                assert!(
                    x > pill.x && x < pill.x + pill.width,
                    "{x} is out of {pill:?}"
                );
                assert!(
                    y > pill.y && y < pill.y + pill.height,
                    "{y} is out of {pill:?}"
                );
                assert_eq!(pixel[0], pixel[3], "letters are white");
            }
        }
        assert_eq!(picture.words[0].0, 0.0);
        assert_eq!(picture.words[0].1, picture.words[1].0);
        assert_eq!(picture.words[1].1, f64::from(picture.width));
    }
}
