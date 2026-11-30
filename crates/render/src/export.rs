//! A project to a video file.
//!
//! Three threads: one takes pictures from FFmpeg's decoder, one works out and draws frames on the
//! GPU, one hands finished frames to FFmpeg's encoder. Each can be a few frames ahead of the next,
//! so the decoder, the GPU and the encoder all stay busy.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use screenforge_core::project::Project;
use screenforge_core::threads::{self, Role};

use crate::gpu::{Gpu, Painter, Slot, Video};
use crate::ink::Bitmap;
use crate::layout::{self, FrameLayout};
use crate::scene::{Scene, not_supported};
use screenforge_media::{Audio, ColorSpace, Ffmpeg, Kind, Probe, Quality, Reader, WritePlan};

/// How many frames each stage may be ahead.
const AHEAD: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    P720,
    P1080,
    P2160,
    /// The recording's own.
    Own,
}

impl Resolution {
    /// None is as it was recorded.
    fn sides(self) -> Option<(u32, u32)> {
        match self {
            Self::P720 => Some((1280, 720)),
            Self::P1080 => Some((1920, 1080)),
            Self::P2160 => Some((3840, 2160)),
            Self::Own => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// MP4 or MOV, by the output's name.
    Mp4,
    WebM,
    Gif,
}

impl Format {
    /// The format that a file's name ends in.
    pub fn of(file: &Path) -> Option<Self> {
        let extension = file.extension()?.to_string_lossy().to_ascii_lowercase();
        match extension.as_str() {
            "mp4" | "mov" => Some(Self::Mp4),
            "webm" => Some(Self::WebM),
            "gif" => Some(Self::Gif),
            _ => None,
        }
    }

    fn extension(self, output: &Path) -> String {
        match self {
            Self::WebM => "webm".to_owned(),
            // MOV's name decides what is written.
            Self::Mp4 | Self::Gif => match output.extension() {
                Some(extension) if extension.eq_ignore_ascii_case("mov") => "mov".to_owned(),
                _ => "mp4".to_owned(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub output: PathBuf,
    pub format: Format,
    pub resolution: Resolution,
    pub fps: f64,
    pub quality: Quality,
    pub audio: bool,
    pub audio_kbps: u32,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub frames: u64,
    pub encoder: &'static str,
    pub gpu: String,
    pub took: Duration,
}

/// Refuses a project this renderer would not draw in full.
pub fn check(project: &Project) -> Result<()> {
    let missing = not_supported(project);
    if !missing.is_empty() {
        bail!(
            "this renderer cannot draw everything in the project yet: {}",
            missing.join(", ")
        );
    }
    Ok(())
}

fn open(project: &Project, ffmpeg: &Ffmpeg) -> Result<(PathBuf, Probe)> {
    let file = PathBuf::from(&project.result.file_path);
    let probe = ffmpeg.probe(&file)?;
    Ok((file, probe))
}

fn size(project: &Project, probe: &Probe, resolution: Resolution) -> (u32, u32) {
    let frame = project.settings("frame").cloned().unwrap_or_default();
    layout::export_size(
        &FrameLayout::read(&frame),
        (probe.width, probe.height),
        resolution.sides(),
    )
}

/// A frame of the recording, or nothing for a black one.
enum Picture {
    Video(Vec<u8>),
    Black,
}

impl Picture {
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Video(bytes) => Some(bytes),
            Self::Black => None,
        }
    }
}

/// The camera's recording.
struct Film {
    file: PathBuf,
    probe: Probe,
}

impl Film {
    fn looks(&self) -> ((u32, u32), ColorSpace) {
        ((self.probe.width, self.probe.height), self.probe.color)
    }
}

/// The camera's recording, when the video shows it.
fn film(project: &Project, scene: &Scene, ffmpeg: &Ffmpeg) -> Result<Option<Film>> {
    let Some(file) = project
        .result
        .camera_path
        .as_ref()
        .filter(|_| scene.has_webcam())
        .map(PathBuf::from)
    else {
        return Ok(None);
    };
    let probe = ffmpeg.probe(&file)?;
    Ok(Some(Film { file, probe }))
}

/// The window bar's picture. Its color may depend on the recording's first frame.
fn window_bar(
    scene: &mut Scene,
    ffmpeg: &Ffmpeg,
    file: &Path,
    probe: &Probe,
) -> Result<Option<Bitmap>> {
    if scene.bar_follows_page() {
        let mut bytes = vec![0; nv12_size(probe.width, probe.height)];
        if ffmpeg
            .read_frames(file, 0.0, 1.0, 30.0, 1)?
            .next(&mut bytes)?
        {
            let luma = (probe.width * probe.height) as usize;
            scene.bar_follow(&bytes[..luma], (probe.width, probe.height));
        }
    }
    scene.window_bar()
}

/// What a decoder thread reads.
struct Decoding {
    file: PathBuf,
    runs: Vec<Run>,
    frame_size: usize,
    /// Whether ending early is a fault, rather than nothing to show.
    must_last: bool,
}

/// Exports. `progress` hears how many frames are done; `cancel` stops it and removes the file.
pub fn export(
    project: &Project,
    options: &Options,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<Report> {
    check(project)?;
    let started = Instant::now();
    let ffmpeg = Ffmpeg::find()?;
    let (file, probe) = open(project, &ffmpeg)?;
    let (width, height) = size(project, &probe, options.resolution);
    let mut scene = Scene::new(
        project,
        (probe.width, probe.height),
        (width, height),
        options.fps,
    )?;
    let gpu = Gpu::open()?;
    let film = film(project, &scene, &ffmpeg)?;
    let bar = window_bar(&mut scene, &ffmpeg, &file, &probe)?;
    let painter = Painter::new(
        &gpu,
        &scene.look,
        (probe.width, probe.height),
        probe.color,
        film.as_ref().map(Film::looks),
        bar.as_ref(),
    )?;
    let encoder = match options.format {
        Format::WebM => ffmpeg.webm_encoder()?,
        Format::Mp4 | Format::Gif => ffmpeg.encoder()?,
    };
    let total = scene.frame_count();
    let has_sound = options.audio && options.format != Format::Gif;
    let clicks = if has_sound {
        scene.click_track(project, total as f64 / options.fps)
    } else {
        None
    };
    let clicks = match clicks {
        Some(wav) => {
            let path = partial_path(&options.output, "wav")?;
            let guard = RemoveOnDrop(Some(path.clone()));
            std::fs::write(&path, wav)?;
            Some((path, guard))
        }
        None => None,
    };
    let audio = has_sound
        .then(|| {
            Audio::plan(
                project,
                &probe,
                clicks.as_ref().map(|(path, _)| path.as_path()),
            )
        })
        .flatten();

    // Written beside the output and moved there whole, so a failed export leaves nothing behind.
    let partial = partial_path(&options.output, &options.format.extension(&options.output))?;
    let guard = RemoveOnDrop(Some(partial.clone()));
    let mut writer = ffmpeg.write_video(&WritePlan {
        output: partial.clone(),
        kind: match options.format {
            Format::WebM => Kind::WebM,
            Format::Mp4 | Format::Gif => Kind::Mp4,
        },
        width,
        height,
        fps: options.fps,
        encoder,
        quality: match options.format {
            // Made into a GIF from there.
            Format::Gif => Quality::High,
            Format::Mp4 | Format::WebM => options.quality,
        },
        audio,
        audio_kbps: options.audio_kbps,
    })?;

    let screen_runs = runs(&scene, total, Scene::screen_run);
    let frame_size = nv12_size(probe.width, probe.height);
    let (pictures_in, pictures) = sync_channel::<Result<Picture>>(AHEAD);
    let (spent_in, spent) = sync_channel::<Vec<u8>>(AHEAD + 2);
    let (webcams_in, webcams) = sync_channel::<Result<Picture>>(AHEAD);
    let (webcam_spent_in, webcam_spent) = sync_channel::<Vec<u8>>(AHEAD + 2);
    let (drawn_in, drawn) = sync_channel::<Slot>(AHEAD);
    let (free_in, free) = sync_channel::<Slot>(AHEAD + 1);
    for _ in 0..=AHEAD {
        free_in
            .send(painter.slot())
            .map_err(|_| anyhow!("closed"))?;
    }
    let topology = threads::Topology::detect();
    let fps = options.fps;

    std::thread::scope(|scope| -> Result<()> {
        let decoding = |name: &str, job: Decoding, to: SyncSender<Result<Picture>>, spent| {
            let (topology, ffmpeg) = (topology.clone(), ffmpeg.clone());
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn_scoped(scope, move || {
                    threads::settle(&topology, Role::Pipeline);
                    if let Err(error) = decode(&ffmpeg, &job, fps, &to, &spent) {
                        let _ = to.send(Err(error));
                    }
                })
        };
        let screen = Decoding {
            file: file.clone(),
            runs: screen_runs,
            frame_size,
            must_last: true,
        };
        decoding("sf-decode", screen, pictures_in, spent)?;
        let films = film.is_some();
        if let Some(film) = film {
            let camera = Decoding {
                frame_size: nv12_size(film.probe.width, film.probe.height),
                runs: runs(&scene, total, Scene::webcam_run),
                file: film.file,
                must_last: false,
            };
            decoding("sf-decode-cam", camera, webcams_in, webcam_spent)?;
        }

        let painter = &painter;
        let writer_topology = topology.clone();
        let encode = std::thread::Builder::new()
            .name("sf-encode".into())
            .spawn_scoped(scope, move || -> Result<()> {
                threads::settle(&writer_topology, Role::Pipeline);
                while let Ok(slot) = drawn.recv() {
                    let input = writer.input()?;
                    let written =
                        painter.read(&slot, |bytes| std::io::Write::write_all(input, bytes));
                    if let Err(error) = written {
                        // A closed pipe only says that FFmpeg ended; FFmpeg says why.
                        writer.finish()?;
                        return Err(error);
                    }
                    // Nobody waits for the last few.
                    let _ = free_in.send(slot);
                }
                writer.finish()
            })?;

        // Every early return drops the channels, which ends the other two threads.
        let drawing = (|| -> Result<()> {
            for index in 0..total {
                if cancel.load(Ordering::Relaxed) {
                    bail!("cancelled");
                }
                let picture = pictures.recv().context("the decoder stopped")??;
                let webcam = if films {
                    webcams.recv().context("the camera's decoder stopped")??
                } else {
                    Picture::Black
                };
                let Ok(slot) = free.recv() else { break };
                let frame = scene.frame(index)?;
                let video = Video {
                    screen: picture.bytes(),
                    webcam: webcam.bytes(),
                };
                painter.draw(&frame, video, &slot)?;
                for (picture, spent) in [(picture, &spent_in), (webcam, &webcam_spent_in)] {
                    if let Picture::Video(bytes) = picture {
                        let _ = spent.try_send(bytes);
                    }
                }
                if drawn_in.send(slot).is_err() {
                    break;
                }
                progress(index + 1, total);
            }
            Ok(())
        })();
        drop(drawn_in);
        drop(pictures);
        drop(webcams);
        let encoded = encode
            .join()
            .map_err(|_| anyhow!("the encoder thread failed"))?;
        // Drawing stops quietly when the encoder ends, so its own failure is the decoder's or a
        // cancellation.
        drawing.and(encoded)
    })?;

    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let mut done = partial;
    let mut guards = vec![guard];
    if options.format == Format::Gif {
        let gif = partial_path(&options.output, "gif")?;
        guards.push(RemoveOnDrop(Some(gif.clone())));
        ffmpeg.write_gif(&done, &gif, options.fps)?;
        done = gif;
    }
    std::fs::rename(&done, &options.output)
        .with_context(|| format!("writing {}", options.output.display()))?;
    if let Some(last) = guards.pop() {
        last.keep();
    }
    Ok(Report {
        output: options.output.clone(),
        width,
        height,
        frames: total,
        encoder,
        gpu: gpu.name.clone(),
        took: started.elapsed(),
    })
}

/// Frames in a row that come from one segment, or from none.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    /// Where the recording starts and how fast it plays; `None` is black.
    source: Option<(f64, f64)>,
    frames: u64,
}

/// `of` says which segment a frame is from, where in the recording, and how fast it plays.
fn runs(
    scene: &Scene,
    total: u64,
    of: impl Fn(&Scene, u64) -> Option<(String, f64, f64)>,
) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last: Option<Option<String>> = None;
    for index in 0..total {
        let found = of(scene, index);
        let id = found.as_ref().map(|(id, ..)| id.clone());
        if last.as_ref() == Some(&id) {
            if let Some(run) = runs.last_mut() {
                run.frames += 1;
            }
            continue;
        }
        let source = found.map(|(_, start, speed)| (start, speed));
        runs.push(Run { source, frames: 1 });
        last = Some(id);
    }
    runs
}

fn decode(
    ffmpeg: &Ffmpeg,
    job: &Decoding,
    fps: f64,
    pictures: &SyncSender<Result<Picture>>,
    spent: &Receiver<Vec<u8>>,
) -> Result<()> {
    for run in &job.runs {
        let mut left = run.frames;
        if let Some((start, speed)) = run.source {
            let mut reader = ffmpeg.read_frames(&job.file, start, speed, fps, run.frames)?;
            while left > 0 {
                let mut bytes = spent.try_recv().unwrap_or_else(|_| vec![0; job.frame_size]);
                if !reader.next(&mut bytes)? {
                    if job.must_last {
                        return Err(short(reader));
                    }
                    break;
                }
                if pictures.send(Ok(Picture::Video(bytes))).is_err() {
                    return Ok(());
                }
                left -= 1;
            }
        }
        for _ in 0..left {
            if pictures.send(Ok(Picture::Black)).is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn short(reader: Reader) -> anyhow::Error {
    let said = reader.failure();
    if said.is_empty() {
        anyhow!("the recording is shorter than the project says")
    } else {
        anyhow!("the recording could not be read: {said}")
    }
}

fn nv12_size(width: u32, height: u32) -> usize {
    (width * height + width.div_ceil(2) * height.div_ceil(2) * 2) as usize
}

/// One frame as RGBA pixels, drawn as the export would.
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// What the project has that is not in the picture.
    pub missing: Vec<String>,
}

/// Draws the project at `time` seconds, in a picture about `height` pixels high.
pub fn still(project: &Project, time: f64, resolution: Resolution) -> Result<Still> {
    const FPS: f64 = 30.0;
    let ffmpeg = Ffmpeg::find()?;
    let (file, probe) = open(project, &ffmpeg)?;
    let (width, height) = size(project, &probe, resolution);
    let mut scene = Scene::new(project, (probe.width, probe.height), (width, height), FPS)?;
    let wanted = ((time.max(0.0) * FPS).round() as u64).min(scene.frame_count() - 1);
    // Movement builds up: two seconds is long enough for every spring to settle.
    let mut frame = scene.frame(wanted.saturating_sub(60))?;
    for index in wanted.saturating_sub(60) + 1..=wanted {
        frame = scene.frame(index)?;
    }
    let read = |file: &Path, probe: &Probe, start: f64| -> Result<Option<Vec<u8>>> {
        let mut bytes = vec![0; nv12_size(probe.width, probe.height)];
        let mut reader = ffmpeg.read_frames(file, start, 1.0, FPS, 1)?;
        Ok(reader.next(&mut bytes)?.then_some(bytes))
    };
    let screen = match frame.source {
        Some(start) => Some(
            read(&file, &probe, start)?
                .context("the recording is shorter than the project says")?,
        ),
        None => None,
    };
    let film = film(project, &scene, &ffmpeg)?;
    let webcam = match (&film, frame.webcam_source) {
        (Some(film), Some(start)) => read(&film.file, &film.probe, start)?,
        _ => None,
    };
    let gpu = Gpu::open()?;
    let bar = window_bar(&mut scene, &ffmpeg, &file, &probe)?;
    let painter = Painter::new(
        &gpu,
        &scene.look,
        (probe.width, probe.height),
        probe.color,
        film.as_ref().map(Film::looks),
        bar.as_ref(),
    )?;
    let video = Video {
        screen: screen.as_deref(),
        webcam: webcam.as_deref(),
    };
    let pixels = painter.still(&frame, video)?;
    Ok(Still {
        width,
        height,
        pixels,
        missing: not_supported(project),
    })
}

impl Still {
    fn image(&self) -> Result<image::RgbImage> {
        let image = image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
            .context("the picture has the wrong size")?;
        // Every pixel is opaque, and without alpha the file is smaller.
        Ok(image::DynamicImage::ImageRgba8(image).into_rgb8())
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        self.image()?
            .write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(bytes.into_inner())
    }

    /// Smaller than a PNG, for looking at.
    pub fn jpeg(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85);
        self.image()?.write_with_encoder(encoder)?;
        Ok(bytes)
    }
}

fn partial_path(output: &Path, extension: &str) -> Result<PathBuf> {
    let name = output
        .file_name()
        .context("the output needs a file name")?
        .to_string_lossy();
    let process = std::process::id();
    Ok(output.with_file_name(format!(".{name}.{process}.partial.{extension}")))
}

struct RemoveOnDrop(Option<PathBuf>);

impl RemoveOnDrop {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}
