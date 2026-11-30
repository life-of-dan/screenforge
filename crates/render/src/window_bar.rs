//! A window's title bar over the recording: a port of `src/lib/window-bar`.

use anyhow::Result;
use screenforge_core::project::Project;
use serde_json::Value;

use crate::ink::Bitmap;
use crate::layout::{BarStyle, bar_height};
use crate::scene::color;
use crate::text::{Face, Pen, width};

struct Colors {
    bar: &'static str,
    divider: &'static str,
    address: &'static str,
    edge: &'static str,
    text: &'static str,
    icon: &'static str,
}

const LIGHT: Colors = Colors {
    bar: "#F2F3F5",
    divider: "#DFE2E6",
    address: "#FFFFFF",
    edge: "#DFE2E6",
    text: "#3F4652",
    icon: "#5B6472",
};
const DARK: Colors = Colors {
    bar: "#2B2D32",
    divider: "#17181B",
    address: "#1E2024",
    edge: "#3A3D43",
    text: "#D3D6DC",
    icon: "#A3A9B3",
};

const LOCK: &str = "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 11V7a4 4 0 0 1 8 0v4";
const BACK: &str = "M15 18l-6-6 6-6";
const FORWARD: &str = "M9 18l6-6-6-6";
const RELOAD: &str = "M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5";
const MINIMIZE: &str = "M0 5h10";
const MAXIMIZE: &str = "M0.5 0.5h9v9h-9z";
const CLOSE: &str = "M0 0l10 10M10 0L0 10";

const ELLIPSIS: char = '\u{2026}';

/// How many rows under the bar decide whether it is light or dark.
pub const SAMPLE_ROWS: usize = 24;

pub struct WindowBar {
    style: BarStyle,
    /// None follows the page: a bright one gets a light bar.
    dark: Option<bool>,
    /// Whether there is a place for text, even if there is none to put there.
    has_center: bool,
    text: String,
    is_address: bool,
    lock: bool,
    /// Dots and the name alone, in an upright video.
    compact: bool,
}

/// One word with a dot in its host.
fn looks_like_address(text: &str) -> bool {
    let text = text.trim();
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    if text.is_empty() || text.contains(char::is_whitespace) {
        return false;
    }
    let host = text.split('/').next().unwrap_or_default();
    host.rsplit_once('.')
        .is_some_and(|(name, end)| !name.is_empty() && !end.is_empty())
}

/// What the page is called, from its window's title: without the app's name at its end.
fn page_title(title: &str, app: &str) -> String {
    const BROWSERS: [&str; 9] = [
        "Google Chrome",
        "Chromium",
        "Microsoft Edge",
        "Mozilla Firefox",
        "Firefox",
        "Brave",
        "Opera",
        "Arc",
        "Safari",
    ];
    let mut title = title.trim();
    for name in [app].into_iter().chain(BROWSERS) {
        for dash in [" - ", " \u{2013} ", " \u{2014} ", " | "] {
            if let Some((page, last)) = title.rsplit_once(dash)
                && !name.is_empty()
                && last.to_lowercase() == name.to_lowercase()
            {
                title = page.trim_end();
            }
        }
    }
    title.trim().to_owned()
}

impl WindowBar {
    /// None when there is none.
    pub fn read(project: &Project) -> Option<Self> {
        let frame = project.settings("frame")?;
        let settings = &frame["windowBar"];
        let style = BarStyle::read(settings)?;
        let word = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
        let center = settings["center"].as_str().unwrap_or("url");
        let source = project.result.extra.get("captureSource");
        let title = source
            .filter(|source| source["kind"] == "window")
            .map(|source| page_title(&word(source, "windowTitle"), &word(source, "appName")))
            .unwrap_or_default();
        let custom = word(settings, "customText").trim().to_owned();
        let is_address =
            matches!(center, "url" | "domain") || center == "custom" && looks_like_address(&custom);
        let text = match center {
            "custom" => custom,
            "title" => title,
            // Recordings do not know what addresses they showed.
            _ => String::new(),
        };
        Some(Self {
            style,
            dark: match settings["theme"].as_str() {
                Some("light") => Some(false),
                Some("dark") => Some(true),
                _ => None,
            },
            has_center: center != "none",
            text,
            is_address,
            lock: is_address && style != BarStyle::Windows,
            compact: frame["aspectRatioId"] == "9:16",
        })
    }

    /// Whether it needs to know how bright the page is.
    pub fn follows_page(&self) -> bool {
        self.dark.is_none()
    }

    pub fn follow(&mut self, brightness: f64) {
        self.dark.get_or_insert(brightness <= 0.5);
    }

    /// The bar over a window `wide` canvas pixels wide, `sharp` pixels to each.
    pub fn draw(&self, wide: f64, sharp: f64) -> Result<Bitmap> {
        let height = bar_height(self.style.height(), wide);
        let colors = if self.dark == Some(true) {
            &DARK
        } else {
            &LIGHT
        };
        let mut page = Page {
            out: String::new(),
            words: Vec::new(),
            k: height / self.style.height(),
            height,
            colors,
            pen: Pen::new(),
        };
        let k = page.k;
        page.rect(0.0, 0.0, wide, height, 0.0, colors.bar, None);
        let divider = k.max(1.0);
        page.rect(
            0.0,
            height - divider,
            wide,
            divider,
            0.0,
            colors.divider,
            None,
        );
        match self.style {
            BarStyle::Windows => {
                let controls = 46.0 * k;
                let left = 14.0 * k;
                let room = wide - left - 3.0 * controls - 8.0 * k;
                self.label(&mut page, left, room, false, false);
                for (index, icon) in [MINIMIZE, MAXIMIZE, CLOSE].into_iter().enumerate() {
                    let size = 10.0 * k;
                    let x = wide - (3 - index) as f64 * controls + (controls - size) / 2.0;
                    page.icon(icon, 10.0, x, size, 1.0, colors.text, 1.0);
                }
            }
            BarStyle::Mac => {
                let dots = page.dots();
                if self.compact {
                    let room = wide - 2.0 * (dots + 8.0 * k);
                    self.label(&mut page, wide / 2.0, room, true, false);
                } else if self.has_center {
                    let (w, h) = (wide * 0.44, 24.0 * k);
                    page.rect(
                        (wide - w) / 2.0,
                        (height - h) / 2.0,
                        w,
                        h,
                        6.0 * k,
                        colors.address,
                        Some((colors.edge, k.max(1.0))),
                    );
                    self.label(&mut page, wide / 2.0, w - 20.0 * k, true, self.lock);
                }
            }
            BarStyle::Browser if self.compact => {
                self.label(&mut page, wide / 2.0, wide - 28.0 * k, true, self.lock);
            }
            BarStyle::Browser => {
                let size = 14.0 * k;
                let mut x = 14.0 * k;
                for icon in [BACK, FORWARD, RELOAD] {
                    page.icon(icon, 24.0, x, size, 2.0, colors.icon, 1.0);
                    x += size + 12.0 * k;
                }
                let left = x + 2.0 * k;
                let room = (wide - 14.0 * k - left).max(0.0);
                let h = 26.0 * k;
                page.rect(
                    left,
                    (height - h) / 2.0,
                    room,
                    h,
                    13.0 * k,
                    colors.address,
                    Some((colors.edge, k.max(1.0))),
                );
                self.label(
                    &mut page,
                    left + 12.0 * k,
                    room - 24.0 * k,
                    false,
                    self.lock,
                );
            }
        }
        page.finish(wide, sharp)
    }

    /// The text, cut to fit, from `x` on or about it, with its lock.
    fn label(&self, page: &mut Page, x: f64, room: f64, centered: bool, lock: bool) {
        let size = 12.0 * page.k;
        let before = if lock { 16.0 * page.k } else { 0.0 };
        let text = fit_text(
            &self.text,
            (room - before).max(0.0),
            self.is_address,
            |text| page.measure(text, size),
        );
        if text.is_empty() {
            return;
        }
        let total = before + page.measure(&text, size);
        let left = if centered { x - total / 2.0 } else { x };
        if lock {
            let color = page.colors.text;
            page.icon(LOCK, 24.0, left, 10.0 * page.k, 2.6, color, 0.8);
        }
        page.words.push((text, left + before, size));
    }
}

/// Text that fits: an address keeps its host and last part, other text its beginning.
fn fit_text(
    text: &str,
    room: f64,
    is_address: bool,
    mut measure: impl FnMut(&str) -> f64,
) -> String {
    if text.is_empty() || measure(text) <= room {
        return text.to_owned();
    }
    if is_address && let Some((host, path)) = text.split_once('/') {
        let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
        if let [_, .., last] = parts.as_slice() {
            let short = format!("{host}/{ELLIPSIS}/{last}");
            if measure(&short) <= room {
                return short;
            }
        }
    }
    let letters: Vec<char> = text.chars().collect();
    for keep in (0..letters.len()).rev() {
        let cut = if is_address {
            let start = keep.div_ceil(2);
            let end = keep - start;
            letters[..start]
                .iter()
                .chain([&ELLIPSIS])
                .chain(&letters[letters.len() - end..])
                .collect::<String>()
        } else {
            let start: String = letters[..keep].iter().collect();
            format!("{}{ELLIPSIS}", start.trim_end())
        };
        if measure(&cut) <= room {
            return cut;
        }
    }
    String::new()
}

struct Page {
    out: String,
    /// Text, where it begins, and its size.
    words: Vec<(String, f64, f64)>,
    k: f64,
    height: f64,
    colors: &'static Colors,
    pen: Pen,
}

impl Page {
    fn face() -> Face {
        Face::new("Inter", 500)
    }

    fn measure(&mut self, text: &str, size: f64) -> f64 {
        // At a size that rounds little, and scaled.
        width(&self.pen.shape(text, &Self::face(), 100.0)) * size / 100.0
    }

    #[allow(clippy::too_many_arguments)]
    fn rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        fill: &str,
        edge: Option<(&str, f64)>,
    ) {
        self.out.push_str(&format!(
            "<rect x='{x}' y='{y}' width='{w}' height='{h}' rx='{r}' fill='{fill}'/>"
        ));
        if let Some((color, thick)) = edge {
            let inset = thick / 2.0;
            self.out.push_str(&format!(
                "<rect x='{}' y='{}' width='{}' height='{}' rx='{}' fill='none' stroke='{color}' \
                 stroke-width='{thick}'/>",
                x + inset,
                y + inset,
                (w - thick).max(0.0),
                (h - thick).max(0.0),
                (r - inset).max(0.0)
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn icon(
        &mut self,
        path: &str,
        units: f64,
        x: f64,
        size: f64,
        thick: f64,
        color: &str,
        alpha: f64,
    ) {
        self.out.push_str(&format!(
            "<path d='{path}' transform='translate({x} {}) scale({})' fill='none' \
             stroke='{color}' stroke-width='{thick}' stroke-linecap='round' \
             stroke-linejoin='round' stroke-opacity='{alpha}'/>",
            self.height / 2.0 - size / 2.0,
            size / units
        ));
    }

    /// Close, minimize, zoom. Where the last one ends.
    fn dots(&mut self) -> f64 {
        let (r, edge) = (6.0 * self.k, 0.5 * self.k);
        let mut x = 14.0 * self.k;
        for color in ["#FF5F57", "#FEBC2E", "#28C840"] {
            let (cx, cy) = (x + r, self.height / 2.0);
            self.out.push_str(&format!(
                "<circle cx='{cx}' cy='{cy}' r='{r}' fill='{color}'/><circle cx='{cx}' cy='{cy}' \
                 r='{}' fill='none' stroke='#000' stroke-opacity='0.18' stroke-width='{edge}'/>",
                r - edge / 2.0
            ));
            x += 2.0 * r + 8.0 * self.k;
        }
        x - 8.0 * self.k
    }

    fn finish(mut self, wide: f64, sharp: f64) -> Result<Bitmap> {
        let size = (
            (wide * sharp).ceil() as u32,
            (self.height * sharp).ceil() as u32,
        );
        let mut picture = Bitmap::of_svg(&self.out, [0.0, 0.0, wide, self.height], size)?;
        let [r, g, b] = color(self.colors.text);
        for (text, x, size) in &self.words {
            let buffer = self.pen.shape(text, &Self::face(), (size * sharp) as f32);
            // Inter's baseline, below the middle of a line.
            let y = (self.height / 2.0 + 0.36 * size) * sharp;
            let at = ((x * sharp) as f32, y as f32);
            self.pen.ink(&buffer, at, [r, g, b, 1.0], &mut picture);
        }
        Ok(picture)
    }
}

/// How bright the top of a page is, from the luma of a frame's rows.
pub fn brightness(luma: &[u8], wide: usize, top: usize) -> f64 {
    let rows = luma.chunks_exact(wide.max(1)).skip(top).take(SAMPLE_ROWS);
    let (mut sum, mut count) = (0_u64, 0_u64);
    for value in rows.flatten() {
        sum += u64::from(*value);
        count += 1;
    }
    if count == 0 {
        return 1.0;
    }
    ((sum as f64 / count as f64 - 16.0) / 219.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bar(settings: Value, source: Value) -> Option<WindowBar> {
        let project = json!({ "id": "p", "name": "p", "frame": { "windowBar": settings },
            "result": { "filePath": "/a", "duration": 1.0, "captureSource": source } });
        WindowBar::read(&serde_json::from_value(project).unwrap())
    }

    #[test]
    fn it_says_what_it_is_set_to() {
        assert!(bar(json!({ "style": "none" }), json!(null)).is_none());
        let custom = bar(
            json!({ "style": "browser", "center": "custom",
                "customText": " example.com/a " }),
            json!(null),
        )
        .unwrap();
        assert_eq!(custom.text, "example.com/a");
        assert!(custom.lock);
        let title = bar(
            json!({ "style": "windows", "center": "title" }),
            json!({ "kind": "window", "appName": "Firefox",
                "windowTitle": "My page \u{2014} Mozilla Firefox" }),
        )
        .unwrap();
        assert_eq!((title.text.as_str(), title.lock), ("My page", false));
    }

    #[test]
    fn it_follows_the_page() {
        let mut bar = bar(json!({ "style": "mac", "theme": "auto" }), json!(null)).unwrap();
        assert!(bar.follows_page());
        bar.follow(0.2);
        assert_eq!(bar.dark, Some(true));
        assert!(brightness(&[235; 64], 8, 0) > 0.99);
        assert!(brightness(&[16; 64], 8, 2) < 0.01);
        assert_eq!(brightness(&[], 8, 0), 1.0);
    }

    #[test]
    fn long_text_is_cut() {
        let measure = |text: &str| text.chars().count() as f64;
        assert_eq!(
            fit_text("Quarterly review", 12.0, false, measure),
            "Quarterly r\u{2026}"
        );
        assert_eq!(
            fit_text("a.com/one/two/three", 13.0, true, measure),
            "a.com/\u{2026}/three"
        );
        assert_eq!(fit_text("abcdefghij", 5.0, true, measure), "ab\u{2026}ij");
        assert_eq!(fit_text("abc", 0.0, true, measure), "");
    }

    #[test]
    fn every_style_is_drawn() {
        for style in ["mac", "windows", "browser"] {
            let settings = json!({ "style": style, "center": "custom",
                "customText": "example.com/page", "theme": "dark" });
            let picture = bar(settings, json!(null))
                .unwrap()
                .draw(800.0, 2.0)
                .unwrap();
            assert_eq!(picture.width, 1600, "{style}");
            assert_eq!(picture.pixels[..4], [0x2B, 0x2D, 0x32, 255], "{style}");
            // Something is written on it.
            assert!(
                picture.pixels.chunks(4).any(|pixel| pixel[0] > 180),
                "{style}"
            );
        }
    }

    #[test]
    fn addresses_are_told_from_other_words() {
        assert!(looks_like_address("example.com"));
        assert!(looks_like_address(
            "https://a.b/c d".split(' ').next().unwrap()
        ));
        for text in ["", "two words.com", "nodot", "a."] {
            assert!(!looks_like_address(text), "{text}");
        }
    }
}
