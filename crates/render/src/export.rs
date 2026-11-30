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

use crate::gpu::{Gpu, Painter, Slot};
use crate::layout::{self, FrameLayout};
use crate::scene::{Scene, not_supported};
use screenforge_media::{Audio, Ffmpeg, Probe, Quality, Reader, WritePlan};

/// How many frames each stage may be ahead.
const AHEAD: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    P720,
    P1080,
    P2160,
}

impl Resolution {
    fn sides(self) -> (u32, u32) {
        match self {
            Self::P720 => (1280, 720),
            Self::P1080 => (1920, 1080),
            Self::P2160 => (3840, 2160),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub output: PathBuf,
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
    let painter = Painter::new(&gpu, &scene.look, (probe.width, probe.height), probe.color)?;
    let encoder = ffmpeg.encoder()?;
    let total = scene.frame_count();
    let audio = options
        .audio
        .then(|| Audio::plan(project, &probe))
        .flatten();

    // Written beside the output and moved there whole, so a failed export leaves nothing behind.
    let partial = partial_path(&options.output)?;
    let guard = RemoveOnDrop(Some(partial.clone()));
    let mut writer = ffmpeg.write_video(&WritePlan {
        output: partial.clone(),
        width,
        height,
        fps: options.fps,
        encoder,
        quality: options.quality,
        audio,
        audio_kbps: options.audio_kbps,
    })?;

    let runs = runs(&scene, total);
    let frame_size = nv12_size(probe.width, probe.height);
    let (pictures_in, pictures) = sync_channel::<Result<Picture>>(AHEAD);
    let (spent_in, spent) = sync_channel::<Vec<u8>>(AHEAD + 2);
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
        let reader_topology = topology.clone();
        let (reader_ffmpeg, reader_file) = (ffmpeg.clone(), file.clone());
        std::thread::Builder::new()
            .name("sf-decode".into())
            .spawn_scoped(scope, move || {
                threads::settle(&reader_topology, Role::Pipeline);
                let result = decode(
                    &reader_ffmpeg,
                    &reader_file,
                    &runs,
                    fps,
                    frame_size,
                    &pictures_in,
                    &spent,
                );
                if let Err(error) = result {
                    let _ = pictures_in.send(Err(error));
                }
            })?;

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
                let Ok(slot) = free.recv() else { break };
                let frame = scene.frame(index);
                match picture {
                    Picture::Video(bytes) => {
                        painter.draw(&frame, Some(&bytes), &slot)?;
                        let _ = spent_in.try_send(bytes);
                    }
                    Picture::Black => painter.draw(&frame, None, &slot)?,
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
    std::fs::rename(&partial, &options.output)
        .with_context(|| format!("writing {}", options.output.display()))?;
    guard.keep();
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

fn runs(scene: &Scene, total: u64) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last: Option<Option<String>> = None;
    for index in 0..total {
        let segment = scene.segment_of(index);
        let id = segment.map(|segment| segment.id.clone());
        if last.as_ref() == Some(&id) {
            if let Some(run) = runs.last_mut() {
                run.frames += 1;
            }
            continue;
        }
        let source = segment.and_then(|segment| Some((scene.source_time(index)?, segment.speed)));
        runs.push(Run { source, frames: 1 });
        last = Some(id);
    }
    runs
}

fn decode(
    ffmpeg: &Ffmpeg,
    file: &Path,
    runs: &[Run],
    fps: f64,
    frame_size: usize,
    pictures: &SyncSender<Result<Picture>>,
    spent: &Receiver<Vec<u8>>,
) -> Result<()> {
    for run in runs {
        let Some((start, speed)) = run.source else {
            for _ in 0..run.frames {
                if pictures.send(Ok(Picture::Black)).is_err() {
                    return Ok(());
                }
            }
            continue;
        };
        let mut reader = ffmpeg.read_frames(file, start, speed, fps, run.frames)?;
        for _ in 0..run.frames {
            let mut bytes = spent.try_recv().unwrap_or_else(|_| vec![0; frame_size]);
            if !reader.next(&mut bytes)? {
                return Err(short(reader));
            }
            if pictures.send(Ok(Picture::Video(bytes))).is_err() {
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
    let mut frame = scene.frame(wanted.saturating_sub(60));
    for index in wanted.saturating_sub(60) + 1..=wanted {
        frame = scene.frame(index);
    }
    let mut video = None;
    if let Some(start) = frame.source {
        let mut bytes = vec![0; nv12_size(probe.width, probe.height)];
        let mut reader = ffmpeg.read_frames(&file, start, 1.0, FPS, 1)?;
        if !reader.next(&mut bytes)? {
            return Err(short(reader));
        }
        video = Some(bytes);
    }
    let gpu = Gpu::open()?;
    let painter = Painter::new(&gpu, &scene.look, (probe.width, probe.height), probe.color)?;
    let pixels = painter.still(&frame, video.as_deref())?;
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

fn partial_path(output: &Path) -> Result<PathBuf> {
    let name = output
        .file_name()
        .context("the output needs a file name")?
        .to_string_lossy();
    Ok(output.with_file_name(format!(".{name}.{}.partial.mp4", std::process::id())))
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
