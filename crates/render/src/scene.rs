//! What each frame of a project shows, worked out on the CPU and drawn on the GPU.

use anyhow::{Result, bail};
use screenforge_core::project::{MaskClip, MediaSegment, Project, ZoomClip};
use screenforge_core::timeline::{segment_at, timeline_at};
use serde_json::{Value, json};

use std::sync::Arc;

use crate::captions::{Captions, Shown};
use crate::cinematic::{Around as Surroundings, Cinematic, Shown as Cinema};
use crate::clicks::{self, Sound};
use crate::cursors::{Cursors, Style};
use crate::effects::{Around, Click, Effects, Lens, Moment, Path, Spot};
use crate::ink::{Bitmap, Layer};
use crate::keyboard::Keyboard;
use crate::layout::{self, FrameLayout, Geometry, Placed, Rect};
use crate::motion::{
    Camera, CameraRules, CameraTransform, Cursor, CursorRules, Pointer, Track, camera_target,
};
use crate::moves::{self, Matrix, Moves};
use crate::text_clips::TextClips;
use crate::webcam::{self, Webcam};
use crate::window_bar::{self, WindowBar};

#[derive(Debug, Clone, PartialEq)]
pub enum Background {
    Solid([f32; 3]),
    Gradient {
        angle: f64,
        stops: Vec<(f32, [f32; 3])>,
    },
    /// Index of a built-in wallpaper.
    Wallpaper(usize),
    /// A picture of the user's, as a file has it.
    Picture(Arc<Vec<u8>>),
    /// The recording itself, blurred: the blur's standard deviation in canvas pixels.
    Blurred(f64),
}

/// A cursor drawn on the canvas, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub shape: Pointer,
    /// Where its hotspot is.
    pub at: (f64, f64),
    pub size: f64,
    pub rotation: f64,
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub at: (f64, f64),
    pub radius: f64,
    pub width: f64,
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cover {
    pub area: Rect,
    /// A color, or `None` to blur.
    pub color: Option<[f32; 3]>,
    /// The blur's standard deviation in pixels.
    pub sigma: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The recording time shown; `None` is a black frame.
    pub source: Option<f64>,
    pub camera: CameraTransform,
    /// What a cinematic zoom does to what the camera shows.
    pub cinema: Cinema,
    /// Where the recording is on the canvas, and how round its corners are.
    pub media: Rect,
    /// That, with the window bar over it.
    pub window: Rect,
    pub radius: f64,
    /// Where motion puts the recording, its cursor and its masks.
    pub place: Matrix,
    pub opacity: f64,
    pub lens: Option<Lens>,
    pub spot: Option<Spot>,
    /// Under the cursor and over the recording.
    pub beneath: Vec<Layer>,
    pub rings: Vec<Ring>,
    pub sprites: Vec<Sprite>,
    /// The cursor, where it is not the usual one.
    pub cursor: Vec<Layer>,
    pub covers: Vec<Cover>,
    pub sharpen: f64,
    pub webcam: Option<webcam::Shown>,
    /// The time of the camera's recording shown.
    pub webcam_source: Option<f64>,
    pub keyboard: Option<Layer>,
    pub caption: Option<Shown>,
    pub texts: Vec<Layer>,
}

impl Frame {
    /// Nothing but black.
    fn black(look: &Look) -> Self {
        Self {
            source: None,
            camera: CameraTransform::STILL,
            cinema: Cinema::NOTHING,
            media: look.geometry.media,
            window: look.geometry.window,
            radius: look.radius,
            place: moves::IDENTITY,
            opacity: 1.0,
            lens: None,
            spot: None,
            beneath: Vec::new(),
            rings: Vec::new(),
            sprites: Vec::new(),
            cursor: Vec::new(),
            covers: Vec::new(),
            sharpen: 0.0,
            webcam: None,
            webcam_source: None,
            keyboard: None,
            caption: None,
            texts: Vec::new(),
        }
    }
}

/// The look that stays the same for the whole video.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub width: u32,
    pub height: u32,
    pub geometry: Geometry,
    /// The recording's size, scaled to the canvas, that the geometry is for.
    pub scaled_source: (f64, f64),
    pub background: Background,
    pub radius: f64,
    pub shadow_sigma: f64,
    pub shadow_offset: f64,
    pub shadow_opacity: f64,
}

pub struct Scene {
    pub look: Look,
    pub fps: f64,
    segments: Vec<MediaSegment>,
    zooms: Vec<ZoomClip>,
    masks: Vec<MaskClip>,
    moves: Moves,
    captions: Option<Captions>,
    frame: FrameLayout,
    /// The recording's size once scaled to the canvas.
    scaled: (f64, f64),
    /// How much smaller than the recording the canvas is.
    render_scale: f64,
    /// Where the canvas content starts, when rounding left a pixel over.
    shift: (f64, f64),
    track: Track,
    camera: Camera,
    cinematic: Cinematic,
    camera_rules: CameraRules,
    cursor: Cursor,
    cursor_rules: Option<CursorRules>,
    cursor_size: f64,
    cursors: Option<Cursors>,
    effects: Effects,
    path: Path,
    webcam: Option<Webcam>,
    keyboard: Option<Keyboard>,
    texts: Option<TextClips>,
    /// Where the recording was beside a side camera, and how long ago.
    panel: Option<(Placed, f64)>,
    corner_radius: f64,
    bar: Option<WindowBar>,
    duration: f64,
}

/// How long the recording takes to fill the canvas again after a side camera.
const PANEL_FADE: f64 = 0.4;

/// How much smaller the recording is before it is blurred for the background.
pub const BACKDROP: f64 = 0.25;

/// The wallpapers the editor offers, in its order.
pub const WALLPAPERS: usize = 13;

/// The editor's gradients: name, angle, colors.
type Gradient = (&'static str, f64, &'static [(f32, &'static str)]);

const GRADIENTS: &[Gradient] = &[
    ("ocean", 135.0, &[(0.0, "#0d1b2a"), (1.0, "#1b4332")]),
    (
        "sunset",
        145.0,
        &[(0.0, "#1a1028"), (0.5, "#3d1a3d"), (1.0, "#1a2840")],
    ),
    ("rose", 160.0, &[(0.0, "#1f0a1a"), (1.0, "#2a1028")]),
    (
        "aurora",
        120.0,
        &[(0.0, "#0a1628"), (0.5, "#0a2820"), (1.0, "#1e0a28")],
    ),
    ("ember", 150.0, &[(0.0, "#1a0a05"), (1.0, "#280d0a")]),
    ("slate", 135.0, &[(0.0, "#0a0f18"), (1.0, "#141e2d")]),
    ("forest", 140.0, &[(0.0, "#0a1a0f"), (1.0, "#1a2814")]),
    ("void", 180.0, &[(0.0, "#050508"), (1.0, "#0a0a14")]),
];

pub fn color(text: &str) -> [f32; 3] {
    let digits = text.trim_start_matches('#');
    let wide: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_owned(),
    };
    let channel = |at: usize| {
        wide.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .unwrap_or(0)
    };
    [0, 2, 4].map(|at| f32::from(channel(at)) / 255.0)
}

/// The blur Pixi's BlurFilter makes: its five-tap kernel, repeated.
pub fn pixi_sigma(strength: f64, passes: f64) -> f64 {
    1.292 * strength / passes.sqrt()
}

/// Everything in a project this renderer cannot draw yet. An export that would lose some of it
/// must not go ahead.
pub fn not_supported(project: &Project) -> Vec<String> {
    let mut missing = Vec::new();
    let mut need = |when: bool, what: &str| {
        if when {
            missing.push(what.to_owned());
        }
    };
    for clip in &project.zoom_clips {
        let known = matches!(clip.preset.as_str(), "standard" | "cinematic");
        need(!known, &format!("the {} zoom", clip.preset));
    }
    missing
}

impl Scene {
    /// `source` is the recording's size, `size` the video's.
    pub fn new(project: &Project, source: (u32, u32), size: (u32, u32), fps: f64) -> Result<Self> {
        if fps <= 0.0 || !fps.is_finite() {
            bail!("the frame rate must be above 0");
        }
        let settings = project
            .settings("frame")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let frame = FrameLayout::read(&settings);
        let (source_w, source_h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
        let full = layout::geometry(&frame, source_w, source_h);
        let (width, height) = (f64::from(size.0), f64::from(size.1));
        let render_scale = (width / full.canvas.0.max(1.0)).min(height / full.canvas.1.max(1.0));
        let scaled = (
            (source_w * render_scale).ceil().max(1.0),
            (source_h * render_scale).ceil().max(1.0),
        );
        let mut geometry = layout::geometry(&frame, scaled.0, scaled.1);
        let shift = (
            ((width - geometry.canvas.0) / 2.0).floor(),
            ((height - geometry.canvas.1) / 2.0).floor(),
        );
        for rect in [&mut geometry.media, &mut geometry.window] {
            rect.x += shift.0;
            rect.y += shift.1;
        }

        let background = &settings["background"];
        let number = |key: &str, fallback: f64| background[key].as_f64().unwrap_or(fallback);
        let unit = geometry.canvas.1 / 1080.0;
        let blur = number("shadowBlur", 24.0) * unit;
        let cursor = project
            .settings("cursor")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let setting = |key: &str, fallback: f64| cursor[key].as_f64().unwrap_or(fallback);
        let halflife = setting("halflife", 0.06);
        let word = |key: &str| cursor[key].as_str().unwrap_or_default();
        let content = Rect {
            x: shift.0,
            y: shift.1,
            width: geometry.canvas.0,
            height: geometry.canvas.1,
        };
        let mut zooms = project.zoom_clips.clone();
        zooms.sort_by(|a, b| a.start.total_cmp(&b.start));

        Ok(Self {
            look: Look {
                width: size.0,
                height: size.1,
                background: read_background(background, (width, height)),
                radius: (number("cornerRadius", 12.0) * unit)
                    .min(geometry.window.width.min(geometry.window.height) / 2.0),
                shadow_sigma: pixi_sigma(blur, 3.0),
                shadow_offset: blur * 0.25,
                shadow_opacity: if blur > 0.0 {
                    number("shadowOpacity", 0.5)
                } else {
                    0.0
                },
                geometry,
                scaled_source: scaled,
            },
            fps,
            segments: project.segments(),
            zooms,
            masks: project.mask_clips.clone(),
            moves: Moves::read(project),
            captions: Captions::read(project, content),
            webcam: Webcam::read(project),
            keyboard: Keyboard::read(project, content),
            texts: TextClips::read(project, content),
            panel: None,
            bar: WindowBar::read(project),
            corner_radius: number("cornerRadius", 12.0) * unit,
            scaled,
            render_scale,
            shift,
            track: Track::read(project),
            camera: Camera::new(),
            cinematic: Cinematic::default(),
            camera_rules: CameraRules {
                padding: frame.padding,
                halflife,
                continuous: cursor["continuousTracking"] != false,
            },
            cursor: Cursor::default(),
            cursor_rules: (cursor["enabled"] != false).then(|| CursorRules {
                halflife,
                max_tilt: setting("maxTilt", 4.0)
                    * Style::read(word("style")).map_or(1.0, Style::tilt),
                shrinks: cursor["clickShrink"] == true,
                motion_blur: cursor["motionBlur"] != false,
                hide_after: (cursor["hideWhenIdle"] == true)
                    .then(|| setting("idleHideSeconds", 5.0)),
            }),
            cursor_size: setting("size", 100.0),
            cursors: Style::read(word("style"))
                .map(|style| Cursors::new(style, word("color"), name_tag(&cursor))),
            effects: Effects::new(
                Click::read(word("clickEffect")),
                Around::read(word("effect")),
            ),
            path: Path::default(),
            duration: project.result.duration,
            frame,
        })
    }

    pub fn frame_count(&self) -> u64 {
        let end = self
            .segments
            .iter()
            .map(|segment| segment.timeline_end)
            .fold(0.0, f64::max);
        ((end * self.fps).round() as u64).max(1)
    }

    /// The segment a frame shows, if it shows video.
    pub fn segment_of(&self, index: u64) -> Option<&MediaSegment> {
        segment_at(&self.segments, index as f64 / self.fps).filter(|segment| segment.video_enabled)
    }

    /// Which segment frame `index` is from, where in the recording, and how fast it plays.
    pub fn screen_run(&self, index: u64) -> Option<(String, f64, f64)> {
        let segment = self.segment_of(index)?;
        Some((segment.id.clone(), self.source_time(index)?, segment.speed))
    }

    /// The same of the camera's recording.
    pub fn webcam_run(&self, index: u64) -> Option<(String, f64, f64)> {
        let timeline = index as f64 / self.fps;
        let webcam = self.webcam.as_ref()?;
        let segment = segment_at(&webcam.segments, timeline)?;
        Some((
            segment.id.clone(),
            webcam.source_at(timeline)?,
            segment.speed,
        ))
    }

    /// The sounds of clicks, as a file as long as the video. None when there are none.
    pub fn click_track(&self, project: &Project, length: f64) -> Option<Vec<u8>> {
        let cursor = project.settings("cursor")?;
        let sound = Sound::read(cursor["clickSound"].as_str()?)?;
        let volume = cursor["clickSoundVolume"].as_f64().unwrap_or(0.5);
        if cursor["enabled"] == false || volume <= 0.0 {
            return None;
        }
        let place = |t: f64| timeline_at(&self.segments, t);
        let clicks: Vec<_> = self
            .track
            .clicks
            .iter()
            .filter_map(|click| place(click.0))
            .collect();
        let presses: Vec<_> = self
            .track
            .presses()
            .iter()
            .filter_map(|(t, down)| Some((place(*t)?, *down)))
            .collect();
        let hits = clicks::hits(&clicks, &presses);
        (!hits.is_empty()).then(|| clicks::wav(sound, &hits, volume, length))
    }

    pub fn has_webcam(&self) -> bool {
        self.webcam.is_some()
    }

    pub fn source_time(&self, index: u64) -> Option<f64> {
        let segment = self.segment_of(index)?;
        let latest = (self.duration - 1.0 / 240.0).max(0.0);
        Some(
            segment
                .source_at(index as f64 / self.fps)
                .clamp(0.0, latest),
        )
    }

    /// Works out frame `index`. Frames must be asked for in order: movement builds on the last.
    pub fn frame(&mut self, index: u64) -> Result<Frame> {
        let dt = 1.0 / self.fps;
        let timeline = index as f64 / self.fps;
        let canvas = self.look.geometry.canvas;
        let mut frame = Frame::black(&self.look);
        let Some(t) = self.source_time(index) else {
            return Ok(frame);
        };
        let place = self.track.place(t).map(|place| (place.x, place.y));
        let in_crop = place.map(|place| self.frame.to_crop(place));
        let target = camera_target(&self.zooms, timeline, in_crop);
        let mut camera = self
            .camera
            .step(target, in_crop, self.camera_rules, dt, canvas);
        // The camera moves the content, which starts a pixel in when rounding left one over.
        camera.offset.0 += self.shift.0 * (1.0 - camera.scale);
        camera.offset.1 += self.shift.1 * (1.0 - camera.scale);
        let zoom = target.map_or(1.0, |target| target.scale);
        frame.source = Some(t);
        frame.camera = camera;
        if target.is_some() {
            let around = Surroundings {
                camera,
                center: self.camera.center(),
                cursor: in_crop,
                padding: self.frame.padding.clamp(0.0, 0.95),
                content: Rect {
                    x: self.shift.0,
                    y: self.shift.1,
                    width: canvas.0,
                    height: canvas.1,
                },
            };
            let clip = self
                .zooms
                .iter()
                .find(|clip| timeline >= clip.start && timeline <= clip.end);
            frame.cinema = self.cinematic.step(clip, timeline, dt, &around);
        } else {
            self.cinematic.rest(self.camera.center());
        }

        let webcam = self.webcam.as_ref().and_then(|webcam| {
            let source = webcam.source_at(timeline)?;
            Some((webcam.at(timeline, canvas, zoom)?, source))
        });
        let mut on_panel = self.unpaneled();
        if let Some((mut shown, source)) = webcam {
            if let Some((panel, inset)) = shown.panel {
                on_panel = self.in_panel(panel, inset);
                self.panel = Some((on_panel, 0.0));
            }
            shown.area.x += self.shift.0;
            shown.area.y += self.shift.1;
            frame.webcam = Some(shown);
            frame.webcam_source = Some(source);
        }
        let mut placed = on_panel;
        if frame.webcam.is_none_or(|shown| shown.panel.is_none()) {
            placed = self.leaving_panel(dt);
        }
        (frame.media, frame.window) = (placed.media, placed.window);
        frame.radius = self
            .corner_radius
            .min(frame.window.width.min(frame.window.height) / 2.0);

        let hidden = self
            .segment_of(index)
            .is_some_and(|segment| segment.extra.get("cursorEnabled") == Some(&json!(false)));
        if let Some(rules) = self.cursor_rules.filter(|_| !hidden) {
            self.draw_cursor(t, dt, zoom, camera, on_panel.media, rules, &mut frame)?;
        }

        frame.covers = self
            .masks
            .iter()
            .filter(|mask| timeline >= mask.start && timeline < mask.end)
            .map(|mask| {
                let at = camera.apply((
                    mask.x * canvas.0 + self.shift.0,
                    mask.y * canvas.1 + self.shift.1,
                ));
                Cover {
                    area: Rect {
                        x: at.0,
                        y: at.1,
                        width: mask.width * canvas.0 * camera.scale,
                        height: mask.height * canvas.1 * camera.scale,
                    },
                    color: (mask.kind == "solid").then(|| color(&mask.color)),
                    sigma: pixi_sigma(mask.blur_amount / 2.0, 4.0),
                }
            })
            .collect();

        let gate = crate::motion::smoother_step((camera.scale - 1.75) / 0.25);
        let base = ((1.0 - self.render_scale) * 0.9).max(0.0);
        frame.sharpen = (base + ((camera.scale - 1.0) * 1.2).max(0.0) * gate).min(2.0);
        let pose = self.moves.at(timeline);
        if !pose.is_rest() {
            let media = frame.media;
            let corner = camera.apply((media.x, media.y));
            let panel = Rect {
                x: corner.0,
                y: corner.1,
                width: media.width * camera.scale,
                height: media.height * camera.scale,
            };
            let size = (f64::from(self.look.width), f64::from(self.look.height));
            frame.place = moves::placement(pose, size, panel);
            frame.opacity = pose.opacity;
        }
        if let Some(keyboard) = &mut self.keyboard {
            frame.keyboard = keyboard.at(timeline)?;
        }
        frame.caption = self.captions.as_mut().and_then(|captions| captions.at(t));
        if let Some(texts) = &mut self.texts {
            frame.texts = texts.at(timeline)?;
        }
        Ok(frame)
    }

    /// Where the recording is without a side camera.
    fn unpaneled(&self) -> Placed {
        Placed {
            media: self.look.geometry.media,
            window: self.look.geometry.window,
        }
    }

    /// The recording as large as it fits in a panel.
    fn in_panel(&self, panel: Rect, inset: f64) -> Placed {
        let crop = self.look.geometry.crop;
        let content = Rect {
            x: self.shift.0 + panel.x + inset,
            y: self.shift.1 + panel.y + inset,
            width: (panel.width - inset * 2.0).max(1.0),
            height: (panel.height - inset * 2.0).max(1.0),
        };
        layout::fit(self.frame.bar, content, (crop.width, crop.height))
    }

    /// Where the recording is without a side camera: on its way back from one, for a moment.
    fn leaving_panel(&mut self, dt: f64) -> Placed {
        let there = self.unpaneled();
        let Some((from, elapsed)) = self.panel.take() else {
            return there;
        };
        let elapsed = (elapsed + dt).min(PANEL_FADE);
        let part = crate::motion::ease_in_out(elapsed / PANEL_FADE);
        if part >= 1.0 {
            return there;
        }
        self.panel = Some((from, elapsed));
        let mix = |a: f64, b: f64| a + (b - a) * part;
        let mix = |a: Rect, b: Rect| Rect {
            x: mix(a.x, b.x),
            y: mix(a.y, b.y),
            width: mix(a.width, b.width),
            height: mix(a.height, b.height),
        };
        Placed {
            media: mix(from.media, there.media),
            window: mix(from.window, there.window),
        }
    }

    /// The window bar, once it is known how bright the page under it is.
    pub fn window_bar(&self) -> Result<Option<Bitmap>> {
        // As sharp as a zoom shows it, within reason.
        let zoom = self
            .zooms
            .iter()
            .map(|zoom| zoom.scale)
            .fold(1.0, f64::max)
            .min(4.0);
        let wide = self.look.geometry.window.width;
        self.bar
            .as_ref()
            .map(|bar| bar.draw(wide, zoom))
            .transpose()
    }

    /// Whether the window bar's color depends on the recording's first frame.
    pub fn bar_follows_page(&self) -> bool {
        self.bar.as_ref().is_some_and(WindowBar::follows_page)
    }

    /// Tells the window bar what the recording's first frame is like. `luma` is of the recording
    /// `source` pixels large.
    pub fn bar_follow(&mut self, luma: &[u8], source: (u32, u32)) {
        let top = (self.frame.crop.y * f64::from(source.1)).round().max(0.0) as usize;
        if let Some(bar) = &mut self.bar {
            bar.follow(window_bar::brightness(luma, source.0 as usize, top));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cursor(
        &mut self,
        t: f64,
        dt: f64,
        zoom: f64,
        camera: CameraTransform,
        media: Rect,
        rules: CursorRules,
        frame: &mut Frame,
    ) -> Result<()> {
        let g = self.look.geometry;
        let (fx, fy) = (
            media.width / g.crop.width.max(1.0),
            media.height / g.crop.height.max(1.0),
        );
        let frame_scale = (fx + fy) / 2.0;
        let scaled = self.scaled;
        let warp = frame.cinema.warp;
        let on_canvas = move |(x, y): (f64, f64)| {
            let at = camera.apply((
                media.x + (x * scaled.0 - g.crop.x) * fx,
                media.y + (y * scaled.1 - g.crop.y) * fy,
            ));
            moves::apply(&warp, at)
        };
        let base = g.canvas.1 / 1080.0 * (self.cursor_size / 100.0) * frame_scale * zoom;
        let Some(state) = self.cursor.step(&self.track, t, dt, rules) else {
            return Ok(());
        };
        self.path.record(t, state.x, state.y);
        let velocity = (
            state.velocity.0 * scaled.0 * frame_scale * zoom,
            state.velocity.1 * scaled.1 * frame_scale * zoom,
        );
        let rotation = self.cursor.turn(velocity, rules.max_tilt, dt);
        if !state.visible {
            return Ok(());
        }
        let at = on_canvas((state.x, state.y));

        let clicks: Vec<_> = self
            .track
            .clicks
            .iter()
            .map(|click| (click.0, on_canvas((click.1, click.2))))
            .collect();
        let shown = self.effects.at(
            &Moment {
                t,
                scale: base,
                height: f64::from(self.look.height),
                cursor: at,
                clicks: &clicks,
                path: &self.path,
            },
            on_canvas,
        )?;
        frame.lens = shown.lens;
        frame.spot = shown.spot;
        frame.beneath = shown.layers;

        let speed = velocity.0.hypot(velocity.1);
        let mut ghosts = Vec::new();
        if rules.motion_blur && speed >= 100.0 {
            let reach = (speed * dt * 3.0).min(36.0 * base);
            for step in 1..6 {
                let part = f64::from(step) / 6.0;
                let behind = (
                    at.0 - velocity.0 / speed * reach * part,
                    at.1 - velocity.1 / speed * reach * part,
                );
                ghosts.push((behind, (1.0 - part) * 0.18));
            }
        }
        if self.effects.click == Click::Ripple {
            frame.rings = clicks
                .iter()
                .filter(|click| (0.0..=0.45).contains(&(t - click.0)))
                .map(|(clicked, at)| {
                    let progress = (t - clicked) / 0.45;
                    Ring {
                        at: *at,
                        radius: 32.0 * base * progress,
                        width: 1.5 * base,
                        alpha: (1.0 - progress) * 0.55,
                    }
                })
                .collect();
        }
        let ghost_shape = state.fading.map_or(state.shape, |(shape, _)| shape);
        let mut main = vec![(state.shape, 1.0)];
        if let Some((old, progress)) = state.fading {
            main = vec![(old, 1.0 - progress), (state.shape, progress)];
        }
        if let Some(cursors) = &mut self.cursors {
            let scale = base * state.scale;
            for (behind, alpha) in ghosts {
                let layer =
                    cursors.layer(ghost_shape, state.pressed, t, behind, scale, rotation)?;
                frame.beneath.push(layer.faded(alpha));
            }
            for (shape, alpha) in main {
                let layer = cursors.layer(shape, state.pressed, t, at, scale, rotation)?;
                frame.cursor.push(layer.faded(alpha));
            }
            return Ok(());
        }
        // The cursor images are 52 units across.
        let size = 52.0 * base * state.scale;
        let sprite = |shape, at, alpha| Sprite {
            shape,
            at,
            size,
            rotation,
            alpha,
        };
        for (behind, alpha) in ghosts {
            frame.sprites.push(sprite(ghost_shape, behind, alpha));
        }
        for (shape, alpha) in main {
            frame.sprites.push(sprite(shape, at, alpha));
        }
        Ok(())
    }
}

/// The name beside the cursor, for those that have one.
fn name_tag(cursor: &Value) -> &str {
    cursor["label"].as_str().unwrap_or("You")
}

fn read_background(value: &Value, canvas: (f64, f64)) -> Background {
    let text = |key: &str, fallback: &str| value[key].as_str().unwrap_or(fallback).to_owned();
    match value["type"].as_str().unwrap_or("wallpaper") {
        "solid" => Background::Solid(color(&text("solidColor", "#0f0f14"))),
        "blur" => {
            let intensity = value["blurIntensity"].as_f64().unwrap_or(0.6).max(0.1);
            let side = canvas.0.max(canvas.1) * BACKDROP;
            Background::Blurred(pixi_sigma((side * 0.06 * intensity).round(), 3.0))
        }
        "gradient" => {
            let id = text("gradientPresetId", "ocean");
            if id == "custom" {
                return Background::Gradient {
                    angle: value["gradientAngle"].as_f64().unwrap_or(135.0),
                    stops: vec![
                        (0.0, color(&text("gradientFrom", "#0d1b2a"))),
                        (1.0, color(&text("gradientTo", "#1b4332"))),
                    ],
                };
            }
            let preset = GRADIENTS
                .iter()
                .find(|preset| preset.0 == id)
                .unwrap_or(&GRADIENTS[0]);
            Background::Gradient {
                angle: preset.1,
                stops: preset.2.iter().map(|(at, hex)| (*at, color(hex))).collect(),
            }
        }
        _ => {
            let seed = value["wallpaperSeed"].as_f64().unwrap_or(0.0);
            if let Some(own) = value["customWallpaper"].as_str().filter(|_| seed < 0.0)
                && let Some(picture) = crate::ink::of_data_url(own)
            {
                return Background::Picture(Arc::new(picture));
            }
            Background::Wallpaper(seed.max(0.0) as usize % WALLPAPERS)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(extra: Value) -> Project {
        let mut value = json!({ "id": "p", "name": "p",
            "result": { "filePath": "/a", "duration": 4.0, "startTime": 1000, "mouseData": [
                { "type": "move", "x": 50, "y": 50, "timestamp": 1000 }],
                "recordingArea": { "x": 0, "y": 0, "width": 100, "height": 100 } },
            "frame": { "background": { "type": "solid", "solidColor": "#ff0000", "padding": 0 } } });
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn scene(extra: Value) -> Scene {
        Scene::new(&project(extra), (1920, 1080), (1920, 1080), 30.0).unwrap()
    }

    #[test]
    fn counts_frames_and_shows_black_in_gaps() {
        let mut scene = scene(json!({ "mediaSegments": [
            { "id": "a", "timelineStart": 0, "timelineEnd": 1, "sourceStart": 0, "sourceEnd": 2, "speed": 2 },
            { "id": "b", "timelineStart": 2, "timelineEnd": 3, "sourceStart": 2, "sourceEnd": 3 },
        ] }));
        assert_eq!(scene.frame_count(), 90);
        assert_eq!(scene.source_time(15), Some(1.0));
        assert_eq!(scene.frame(45).unwrap().source, None);
        assert_eq!(scene.source_time(60), Some(2.0));
    }

    #[test]
    fn the_cursor_is_drawn_where_it_was() {
        let frame = scene(json!({})).frame(0).unwrap();
        assert_eq!(frame.sprites.len(), 1);
        let sprite = frame.sprites[0];
        assert!((sprite.at.0 - 960.0).abs() < 0.5 && (sprite.at.1 - 540.0).abs() < 0.5);
        assert!((sprite.size - 52.0).abs() < 1e-6);
        assert!(
            scene(json!({ "cursor": { "enabled": false } }))
                .frame(0)
                .unwrap()
                .sprites
                .is_empty()
        );
    }

    #[test]
    fn masks_follow_the_zoom() {
        let mut scene = scene(json!({
            "zoomClips": [{ "id": "z", "start": 0, "end": 4, "scale": 2, "cx": 0, "cy": 0,
                "easeIn": 0.1, "easeOut": 0.1, "mode": "manual" }],
            "maskClips": [{ "id": "m", "start": 0, "end": 4, "x": 0.25, "y": 0.25, "width": 0.1,
                "height": 0.1, "type": "solid", "blurAmount": 8, "color": "#000000" }],
        }));
        let frame = (0..60)
            .map(|index| scene.frame(index).unwrap())
            .last()
            .unwrap();
        assert_eq!(frame.camera.scale, 2.0);
        let area = frame.covers[0].area;
        assert!(
            (area.x - 960.0).abs() < 1.0 && (area.width - 384.0).abs() < 1e-6,
            "{area:?}"
        );
        assert_eq!(frame.covers[0].color, Some([0.0; 3]));
    }

    #[test]
    fn says_what_it_cannot_draw() {
        assert!(not_supported(&project(json!({}))).is_empty());
        let missing = not_supported(&project(json!({
            "zoomClips": [{ "id": "z", "start": 0, "end": 1, "scale": 2, "cx": 0, "cy": 0,
                "easeIn": 0.1, "easeOut": 0.1, "mode": "manual", "preset": "spiral" }],
        })));
        assert_eq!(missing, ["the spiral zoom"]);
    }

    #[test]
    fn other_cursors_are_pictures_in_the_same_place() {
        let mut scene = scene(json!({ "cursor": { "style": "windows", "clickEffect": "ripple" } }));
        let frame = scene.frame(0).unwrap();
        assert!(frame.sprites.is_empty());
        assert_eq!(frame.cursor.len(), 1);
        // The hotspot, 36 units in at 6 pixels each.
        let place = frame.cursor[0].place;
        let x = place[0][0] * 216.0 + place[0][1] * 216.0 + place[0][2];
        assert!((x - 960.0).abs() < 0.5, "{x}");
    }

    #[test]
    fn the_recording_makes_room_for_a_side_camera_and_takes_it_back() {
        let mut scene = scene(json!({
            "camera": { "enabled": true, "fixedPadding": 20 },
            "cameraClips": [{ "id": "c", "start": 0, "end": 1, "x": 0, "y": 0, "size": 0.2,
                "layout": "left" }],
            "result": { "filePath": "/a", "cameraPath": "/c", "duration": 4.0, "startTime": 1000,
                "recordingArea": { "x": 0, "y": 0, "width": 100, "height": 100 } },
        }));
        let media = |scene: &mut Scene, index| scene.frame(index).unwrap().media;
        let beside = media(&mut scene, 10);
        assert!((beside.x - (576.0 + 20.0)).abs() < 1e-6, "{beside:?}");
        assert!((beside.width - (1344.0 - 40.0)).abs() < 1e-6);
        let between = media(&mut scene, 36);
        assert!(
            between.width > beside.width && between.width < 1920.0,
            "{between:?}"
        );
        for index in 37..50 {
            scene.frame(index).unwrap();
        }
        assert_eq!(media(&mut scene, 50).width, 1920.0);
    }

    #[test]
    fn reads_colors() {
        assert_eq!(color("#ff8000"), [1.0, 128.0 / 255.0, 0.0]);
        assert_eq!(color("#fff"), [1.0; 3]);
        assert_eq!(color("nonsense"), [0.0; 3]);
    }
}
