//! Letters, from the machine's fonts.

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
    Wrap, fontdb,
};

use crate::ink::Bitmap;

/// Which letters.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
}

impl Face {
    pub fn new(family: &str, weight: u16) -> Self {
        Self {
            family: family.to_owned(),
            weight,
            italic: false,
        }
    }
}

/// The machine's fonts. Finding them takes a moment, so it waits until there is something to write.
pub struct Pen {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Default for Pen {
    fn default() -> Self {
        Self::new()
    }
}

impl Pen {
    pub fn new() -> Self {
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

    pub fn shape(&mut self, text: &str, look: &Face, size: f32) -> Buffer {
        let family = match look.family.as_str() {
            "monospace" | "ui-monospace" => Family::Monospace,
            "serif" | "ui-serif" => Family::Serif,
            "system-ui" | "ui-sans-serif" | "sans-serif" | "" => Family::SansSerif,
            name => Family::Name(name),
        };
        let weight = Weight(look.weight);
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
    pub fn reach(&mut self, look: &Face, size: f32) -> (f64, f64) {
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

    /// Draws shaped text with its baseline starting at `pen`, in a premultiplied color.
    pub fn ink(&mut self, buffer: &Buffer, pen: (f32, f32), color: [f32; 4], picture: &mut Bitmap) {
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
                    // Emoji come with colors of their own.
                    let over = match texel {
                        [alpha] => color.map(|part| (part * f32::from(*alpha) + 0.5) as u8),
                        [r, g, b, alpha] => {
                            let times = |value: &u8| {
                                let value = f32::from(*value) * f32::from(*alpha) / 255.0;
                                (value * color[3] + 0.5) as u8
                            };
                            [times(r), times(g), times(b), times(&255)]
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

/// How far shaped text goes.
pub fn width(buffer: &Buffer) -> f64 {
    buffer
        .layout_runs()
        .flat_map(|run| run.glyphs)
        .map(|glyph| f64::from(glyph.w))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_inked_in_their_color() {
        let mut pen = Pen::new();
        let face = Face::new("sans-serif", 600);
        let buffer = pen.shape("HHH", &face, 40.0);
        assert!(width(&buffer) > 40.0);
        let mut picture = Bitmap::new(200, 60);
        pen.ink(&buffer, (4.0, 48.0), [1.0, 0.0, 0.0, 1.0], &mut picture);
        let solid = picture.pixels.chunks(4).filter(|p| p[3] == 255).count();
        assert!(solid > 100, "{solid}");
        assert!(picture.pixels.chunks(4).all(|p| p[1] == 0 && p[2] == 0));
    }
}
