//! Pictures drawn on the CPU, for the GPU to place: what has shapes and letters but little size.

use std::sync::Arc;

use anyhow::{Context, Result};
use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use resvg::usvg;

/// Premultiplied RGBA.
#[derive(Clone, PartialEq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(to, "Bitmap {}x{}", self.width, self.height)
    }
}

/// The widest a picture can be: within every GPU's limit.
const WIDEST: u32 = 8192;

impl Bitmap {
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.clamp(1, WIDEST), height.clamp(1, WIDEST));
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Draws SVG content into a picture of `size` pixels. `view` is the part of the drawing that
    /// fills it: left, top, width, height.
    pub fn of_svg(content: &str, view: [f64; 4], size: (u32, u32)) -> Result<Self> {
        let [x, y, w, h] = view;
        let (width, height) = (size.0.clamp(1, WIDEST), size.1.clamp(1, WIDEST));
        let document = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x} {y} {w} {h}\" \
             width=\"{width}\" height=\"{height}\" preserveAspectRatio=\"none\">{content}</svg>"
        );
        let tree = usvg::Tree::from_str(&document, &usvg::Options::default())
            .context("a drawing is malformed")?;
        let mut map = Pixmap::new(width, height).context("an empty drawing")?;
        resvg::render(&tree, Transform::identity(), &mut map.as_mut());
        Ok(Self::of_map(map))
    }

    fn of_map(map: Pixmap) -> Self {
        Self {
            width: map.width(),
            height: map.height(),
            pixels: map.take(),
        }
    }

    /// Draws another picture over this one.
    pub fn draw(&mut self, over: &Self, x: i32, y: i32) {
        let size = resvg::tiny_skia::IntSize::from_wh(over.width, over.height);
        let own =
            resvg::tiny_skia::PixmapMut::from_bytes(&mut self.pixels, self.width, self.height);
        let (Some(size), Some(mut own)) = (size, own) else {
            return;
        };
        if let Some(over) = Pixmap::from_vec(over.pixels.clone(), size) {
            let paint = PixmapPaint {
                quality: FilterQuality::Nearest,
                ..PixmapPaint::default()
            };
            own.draw_pixmap(x, y, over.as_ref(), &paint, Transform::identity(), None);
        }
    }

    /// Half the size, each pixel the average of four.
    pub fn half(&self) -> Self {
        let mut out = Self::new((self.width / 2).max(1), (self.height / 2).max(1));
        let at = |x: u32, y: u32| {
            let (x, y) = (x.min(self.width - 1), y.min(self.height - 1));
            (y as usize * self.width as usize + x as usize) * 4
        };
        for y in 0..out.height {
            for x in 0..out.width {
                let from = [
                    at(x * 2, y * 2),
                    at(x * 2 + 1, y * 2),
                    at(x * 2, y * 2 + 1),
                    at(x * 2 + 1, y * 2 + 1),
                ];
                let to = (y as usize * out.width as usize + x as usize) * 4;
                for channel in 0..4 {
                    let sum: u32 = from
                        .iter()
                        .map(|at| u32::from(self.pixels[at + channel]))
                        .sum();
                    out.pixels[to + channel] = ((sum + 2) / 4) as u8;
                }
            }
        }
        out
    }
}

/// A picture on a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub picture: Arc<Bitmap>,
    /// Where the corners of the picture go on the canvas: from its pixels, rows of a matrix.
    pub place: [[f64; 3]; 2],
    pub alpha: f64,
    /// Whether it follows the recording's motion.
    pub moves: bool,
}

impl Layer {
    /// Unturned, its left top corner at `at`, so many canvas pixels to each of its own.
    pub fn at(picture: &Arc<Bitmap>, at: (f64, f64), scale: f64) -> Self {
        Self {
            picture: Arc::clone(picture),
            place: [[scale, 0.0, at.0], [0.0, scale, at.1]],
            alpha: 1.0,
            moves: false,
        }
    }

    /// Turned about the point `anchor` of the picture, which goes to `at`.
    pub fn turned(
        picture: &Arc<Bitmap>,
        anchor: (f64, f64),
        at: (f64, f64),
        scale: f64,
        turn: f64,
    ) -> Self {
        let (c, s) = (turn.cos() * scale, turn.sin() * scale);
        Self {
            picture: Arc::clone(picture),
            place: [
                [c, -s, at.0 - c * anchor.0 + s * anchor.1],
                [s, c, at.1 - s * anchor.0 - c * anchor.1],
            ],
            alpha: 1.0,
            moves: false,
        }
    }

    pub fn faded(mut self, alpha: f64) -> Self {
        self.alpha = alpha;
        self
    }

    pub fn moving(mut self) -> Self {
        self.moves = true;
        self
    }
}

/// The bytes of a `data:` address.
pub fn of_data_url(url: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let (head, data) = url.strip_prefix("data:")?.split_once(',')?;
    head.ends_with(";base64")
        .then(|| base64::engine::general_purpose::STANDARD.decode(data).ok())
        .flatten()
}

/// A color as SVG has it.
pub fn css([r, g, b]: [f32; 3]) -> String {
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("rgb({},{},{})", byte(r), byte(g), byte(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_fill_their_picture() {
        let picture = Bitmap::of_svg(
            "<rect x='10' y='0' width='10' height='10' fill='#ff0000' fill-opacity='0.5'/>",
            [0.0, 0.0, 20.0, 10.0],
            (4, 2),
        )
        .unwrap();
        assert_eq!(picture.pixels[..4], [0, 0, 0, 0]);
        // Premultiplied.
        assert_eq!(picture.pixels[12..16], [128, 0, 0, 128]);
        assert!(Bitmap::of_svg("<rect", [0.0, 0.0, 1.0, 1.0], (1, 1)).is_err());
    }

    #[test]
    fn pictures_are_drawn_over_each_other_and_halved() {
        let mut under = Bitmap::new(4, 4);
        let mut over = Bitmap::new(2, 2);
        over.pixels.fill(255);
        under.draw(&over, 1, 1);
        assert_eq!(under.pixels[0], 0);
        assert_eq!(under.pixels[(4 + 1) * 4], 255);
        let half = under.half();
        assert_eq!((half.width, half.height), (2, 2));
        assert_eq!(half.pixels[0], 64);
    }

    #[test]
    fn a_layer_turns_about_its_anchor() {
        let picture = Arc::new(Bitmap::new(10, 10));
        let layer = Layer::turned(&picture, (5.0, 0.0), (100.0, 50.0), 2.0, 1.2);
        let [x, y] = layer.place.map(|row| row[0] * 5.0 + row[1] * 0.0 + row[2]);
        assert!((x - 100.0).abs() < 1e-9 && (y - 50.0).abs() < 1e-9);
    }
}
