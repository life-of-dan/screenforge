//! Where things sit on the canvas (ported from `src/lib/effects/frame/analyze.ts`).

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Aspect {
    Original,
    Fixed(f64),
}

/// The frame settings the layout depends on.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameLayout {
    pub aspect: Aspect,
    /// How tall a window bar is at 1280 wide, where there is one.
    pub bar: Option<f64>,
    /// Fractions of the recording.
    pub crop: Rect,
    pub padding: f64,
}

impl FrameLayout {
    pub fn read(frame: &Value) -> Self {
        let number = |value: &Value, fallback: f64| value.as_f64().unwrap_or(fallback);
        let crop = &frame["cropRect"];
        Self {
            bar: BarStyle::read(&frame["windowBar"]).map(BarStyle::height),
            aspect: match frame["aspectRatioId"].as_str() {
                Some("16:9") => Aspect::Fixed(16.0 / 9.0),
                Some("9:16") => Aspect::Fixed(9.0 / 16.0),
                Some("1:1") => Aspect::Fixed(1.0),
                Some("4:5") => Aspect::Fixed(4.0 / 5.0),
                Some("4:3") => Aspect::Fixed(4.0 / 3.0),
                _ => Aspect::Original,
            },
            crop: Rect {
                x: number(&crop["x"], 0.0),
                y: number(&crop["y"], 0.0),
                width: number(&crop["width"], 1.0),
                height: number(&crop["height"], 1.0),
            },
            padding: number(&frame["background"]["padding"], 0.2),
        }
    }

    /// A position across the recording, as one across the crop.
    pub fn to_crop(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            (x - self.crop.x) / self.crop.width,
            (y - self.crop.y) / self.crop.height,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarStyle {
    Mac,
    Windows,
    Browser,
}

impl BarStyle {
    /// None when no bar is drawn.
    pub fn read(settings: &Value) -> Option<Self> {
        if settings["enabled"] == false {
            return None;
        }
        match settings["style"].as_str()? {
            "mac" => Some(Self::Mac),
            "windows" => Some(Self::Windows),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }

    /// At 1280 wide.
    pub fn height(self) -> f64 {
        match self {
            Self::Mac | Self::Windows => 36.0,
            Self::Browser => 40.0,
        }
    }
}

/// How tall a bar is over a window `width` wide.
pub fn bar_height(base: f64, width: f64) -> f64 {
    (base * width / 1280.0).clamp(24.0, 72.0)
}

/// The recording and the window around it: the same without a window bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub media: Rect,
    pub window: Rect,
}

/// The recording, under its bar if it has one, as large as it fits in a box.
pub fn fit(bar: Option<f64>, content: Rect, crop: (f64, f64)) -> Placed {
    let Some(base) = bar else {
        let scale = (content.width / crop.0.max(1.0)).min(content.height / crop.1.max(1.0));
        let (w, h) = (crop.0 * scale, crop.1 * scale);
        let media = Rect {
            x: content.x + (content.width - w) / 2.0,
            y: content.y + (content.height - h) / 2.0,
            width: w,
            height: h,
        };
        return Placed {
            media,
            window: media,
        };
    };
    let ratio = crop.1 / crop.0.max(1.0);
    let fits = |width: f64| width * ratio + bar_height(base, width) <= content.height;
    let mut width = content.width;
    if !fits(width) {
        // Both the page and the bar grow with the width, so the widest is found by halving.
        let (mut low, mut high) = (0.0, content.width);
        for _ in 0..40 {
            let middle = (low + high) / 2.0;
            if fits(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        width = low;
    }
    let bar = bar_height(base, width);
    let page = width * ratio;
    let x = content.x + (content.width - width) / 2.0;
    let y = content.y + (content.height - page - bar) / 2.0;
    Placed {
        media: Rect {
            x,
            y: y + bar,
            width,
            height: page,
        },
        window: Rect {
            x,
            y,
            width,
            height: page + bar,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub canvas: (f64, f64),
    /// The part of the recording that shows, in its pixels.
    pub crop: Rect,
    /// Where that part is drawn.
    pub media: Rect,
    /// That, with the window bar over it.
    pub window: Rect,
}

/// JavaScript's `Math.round`: halves go up, also below zero.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn round_even(value: f64) -> f64 {
    let rounded = js_round(value);
    if rounded % 2.0 == 0.0 {
        rounded
    } else {
        rounded + 1.0
    }
}

pub fn geometry(frame: &FrameLayout, width: f64, height: f64) -> Geometry {
    let left = js_round(frame.crop.x * width).clamp(0.0, (width - 1.0).max(0.0));
    let top = js_round(frame.crop.y * height).clamp(0.0, (height - 1.0).max(0.0));
    let right = js_round((frame.crop.x + frame.crop.width) * width).clamp(left + 1.0, width);
    let bottom = js_round((frame.crop.y + frame.crop.height) * height).clamp(top + 1.0, height);
    let crop = Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    };

    let canvas = match frame.aspect {
        Aspect::Original => (crop.width, crop.height),
        Aspect::Fixed(ratio) => (round_even(height * ratio), height),
    };
    let content = Rect {
        x: frame.padding * canvas.0 / 2.0,
        y: frame.padding * canvas.1 / 2.0,
        width: canvas.0 * (1.0 - frame.padding),
        height: canvas.1 * (1.0 - frame.padding),
    };
    let Placed { media, window } = fit(frame.bar, content, (crop.width, crop.height));
    Geometry {
        canvas,
        crop,
        media,
        window,
    }
}

/// The size of the exported video: the canvas, fit into the resolution's box either way round. It
/// keeps its own size without one.
pub fn export_size(
    frame: &FrameLayout,
    source: (u32, u32),
    sides: Option<(u32, u32)>,
) -> (u32, u32) {
    let (width, height) = geometry(
        frame,
        f64::from(source.0.max(1)),
        f64::from(source.1.max(1)),
    )
    .canvas;
    let scale = sides.map_or(1.0, |(long, short)| {
        (f64::from(long) / width.max(height).max(1.0))
            .min(f64::from(short) / width.min(height).max(1.0))
    });
    (
        round_even(width * scale) as u32,
        round_even(height * scale) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn frame(value: Value) -> FrameLayout {
        FrameLayout::read(&value)
    }

    #[test]
    fn original_fills_the_canvas_minus_padding() {
        let g = geometry(
            &frame(json!({ "background": { "padding": 0.1 } })),
            1920.0,
            1080.0,
        );
        assert_eq!(g.canvas, (1920.0, 1080.0));
        assert_eq!(
            g.media,
            Rect {
                x: 96.0,
                y: 54.0,
                width: 1728.0,
                height: 972.0
            }
        );
    }

    #[test]
    fn a_crop_sizes_the_original_canvas() {
        let crop = json!({ "x": 0.25, "y": 0.0, "width": 0.5, "height": 1.0 });
        let g = geometry(
            &frame(json!({ "cropRect": crop, "background": { "padding": 0 } })),
            1920.0,
            1080.0,
        );
        assert_eq!(g.canvas, (960.0, 1080.0));
        assert_eq!(
            g.crop,
            Rect {
                x: 480.0,
                y: 0.0,
                width: 960.0,
                height: 1080.0
            }
        );
    }

    #[test]
    fn other_shapes_letterbox_the_recording() {
        let g = geometry(
            &frame(json!({ "aspectRatioId": "1:1", "background": { "padding": 0 } })),
            1920.0,
            1080.0,
        );
        assert_eq!(g.canvas, (1080.0, 1080.0));
        assert_eq!(
            g.media,
            Rect {
                x: 0.0,
                y: 236.25,
                width: 1080.0,
                height: 607.5
            }
        );
    }

    #[test]
    fn exports_fit_the_resolution_either_way_round() {
        let box_1080 = Some((1920, 1080));
        let wide = frame(json!({}));
        assert_eq!(export_size(&wide, (3840, 2160), box_1080), (1920, 1080));
        let tall = frame(json!({ "aspectRatioId": "9:16" }));
        // round_even(1080 * 9 / 16) is 608, so the result is even but not exactly 1080 wide.
        assert_eq!(export_size(&tall, (1920, 1080), box_1080), (1080, 1918));
    }

    #[test]
    fn a_window_bar_takes_its_height_from_the_windows_width() {
        let content = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 2000.0,
        };
        let placed = fit(Some(36.0), content, (1280.0, 720.0));
        assert_eq!(placed.window.height, 756.0);
        assert_eq!(placed.media.y - placed.window.y, 36.0);
        // Too low for that: the whole window shrinks.
        let low = Rect {
            height: 378.0,
            ..content
        };
        let placed = fit(Some(36.0), low, (1280.0, 720.0));
        assert!((placed.window.height - 378.0).abs() < 0.01);
        assert!(placed.window.width < 640.0);
        assert!(BarStyle::read(&serde_json::json!({ "style": "mac", "enabled": false })).is_none());
    }
}
