//! One picture of a screen or a window.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::frames::on_pixels;
use crate::gpu::{Fit, Gpu, Source, read_rgba};
use crate::wayland::{Outcome, Session, Target};

/// Pixels as RGBA, row after row.
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Still {
    pub fn png(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.write_header()?.write_image_data(&self.pixels)?;
        Ok(bytes)
    }

    /// The `area` of it, which is in fractions, from pixel to pixel.
    pub fn cut(&self, area: [f64; 4]) -> Self {
        let (part, (width, height)) = on_pixels(area, (self.width, self.height));
        let (x, y) = (
            (part[0] * self.width as f32).round() as usize,
            (part[1] * self.height as f32).round() as usize,
        );
        let stride = self.width as usize * 4;
        let pixels = (y..y + height as usize)
            .flat_map(|row| &self.pixels[row * stride + x * 4..][..width as usize * 4])
            .copied()
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    /// As large as fits in so many pixels, each the average of those it stands for.
    pub fn shrunk(&self, (widest, highest): (u32, u32)) -> Self {
        let scale = (f64::from(widest) / f64::from(self.width))
            .min(f64::from(highest) / f64::from(self.height));
        if scale >= 1.0 {
            return Self {
                width: self.width,
                height: self.height,
                pixels: self.pixels.clone(),
            };
        }
        let side = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
        let (width, height) = (side(self.width), side(self.height));
        let range = |at: u32, of: u32, from: u32| {
            let first = u64::from(at) * u64::from(from) / u64::from(of);
            let last = (u64::from(at) + 1) * u64::from(from) / u64::from(of);
            first as usize..(last as usize).max(first as usize + 1)
        };
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0_u32; 4];
                let mut count = 0;
                for row in range(y, height, self.height) {
                    for column in range(x, width, self.width) {
                        let at = (row * self.width as usize + column) * 4;
                        for (total, value) in sum.iter_mut().zip(&self.pixels[at..at + 4]) {
                            *total += u32::from(*value);
                        }
                        count += 1;
                    }
                }
                pixels.extend(sum.map(|total| (total / count) as u8));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }
}

/// Takes stills. Opening the GPU and the compositor takes longer than a still does.
pub struct Stills {
    gpu: Gpu,
    session: Session,
}

impl Stills {
    pub fn open() -> Result<Self> {
        Ok(Self {
            gpu: Gpu::open()?,
            session: Session::open()?,
        })
    }

    pub fn take(&mut self, target: &Target) -> Result<Still> {
        let buffer = self
            .session
            .buffer(&self.gpu, target)?
            .context("there is nothing to take a picture of: it is gone")?;
        let stop = AtomicBool::new(false);
        let limit = Duration::from_secs(1);
        let outcome = self.session.take(target, &buffer, false, limit, &stop)?;
        self.session.check()?;
        let Outcome::Taken { upside_down, .. } = outcome else {
            bail!("the compositor sent no picture");
        };
        buffer.upload(&self.gpu);
        let (width, height) = buffer.size();
        let pixels = read_rgba(
            &self.gpu,
            &Source {
                texture: &buffer.texture,
                format: buffer.format,
                upside_down,
                fit: Fit::whole(buffer.size(), buffer.size()),
            },
        )?;
        Ok(Still {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn still() -> Still {
        // 4 by 2, each pixel its number.
        Still {
            width: 4,
            height: 2,
            pixels: (0..8).flat_map(|at| [at, 0, 0, 255]).collect(),
        }
    }

    fn reds(still: &Still) -> Vec<u8> {
        still.pixels.chunks(4).map(|pixel| pixel[0]).collect()
    }

    #[test]
    fn a_part_is_cut_from_pixel_to_pixel() {
        let cut = still().cut([0.5, 0.0, 0.5, 1.0]);
        assert_eq!((cut.width, cut.height), (2, 2));
        assert_eq!(reds(&cut), [2, 3, 6, 7]);
    }

    #[test]
    fn a_small_one_averages() {
        let small = still().shrunk((2, 2));
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(reds(&small), [(1 + 4 + 5) / 4, (2 + 3 + 6 + 7) / 4]);
        // Never larger than it was.
        assert_eq!(still().shrunk((100, 100)).width, 4);
    }

    #[test]
    fn a_still_is_a_png() {
        let bytes = still().png().unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
