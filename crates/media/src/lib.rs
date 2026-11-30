//! FFmpeg, as processes: one reads the recording, one writes the video.

use std::ffi::OsString;
use std::io::{PipeWriter, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use screenforge_core::project::{MediaSegment, Project};
use serde_json::Value;

/// How a recording stores color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorSpace {
    pub hd: bool,
    pub full_range: bool,
}

#[derive(Debug, Clone)]
pub struct Ffmpeg {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub color: ColorSpace,
    pub has_audio: bool,
    pub fps: Option<f64>,
    /// In seconds.
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    Fast,
    #[default]
    Balanced,
    High,
}

/// H.264 encoders, best first. The last one always works where FFmpeg has it.
const ENCODERS: &[&str] = &["h264_nvenc", "h264_vaapi", "libx264", "libopenh264"];

impl Ffmpeg {
    /// `SCREENFORGE_FFMPEG`, else the one on the PATH.
    pub fn find() -> Result<Self> {
        let ffmpeg = std::env::var_os("SCREENFORGE_FFMPEG")
            .filter(|path| !path.is_empty())
            .unwrap_or_else(|| OsString::from("ffmpeg"));
        let ffmpeg = PathBuf::from(ffmpeg);
        // Beside it, unless it was found on the PATH.
        let ffprobe = match ffmpeg.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join("ffprobe"),
            _ => PathBuf::from("ffprobe"),
        };
        let found = Self { ffmpeg, ffprobe };
        found.run(&["-version"]).context("FFmpeg was not found")?;
        Ok(found)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.ffmpeg);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        command
    }

    fn run(&self, arguments: &[&str]) -> Result<()> {
        let output = self
            .command()
            .args(arguments)
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            bail!("{}", last_lines(&output.stderr));
        }
        Ok(())
    }

    /// What ffprobe knows of a file.
    fn describe(&self, file: &Path) -> Result<Value> {
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-of",
                "json",
                "-show_streams",
                "-show_format",
            ])
            .arg(file)
            .stdin(Stdio::null())
            .output()
            .context("ffprobe did not start")?;
        if !output.status.success() {
            bail!(
                "{} cannot be read: {}",
                file.display(),
                last_lines(&output.stderr)
            );
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    fn probe_streams(&self, file: &Path) -> Result<Vec<String>> {
        let found = self.describe(file)?;
        let streams = found["streams"].as_array().map_or(&[][..], Vec::as_slice);
        Ok(streams
            .iter()
            .filter_map(|stream| stream["codec_type"].as_str().map(str::to_owned))
            .collect())
    }

    pub fn probe(&self, file: &Path) -> Result<Probe> {
        let parsed = self.describe(file)?;
        let streams = parsed["streams"].as_array().cloned().unwrap_or_default();
        let kind = |name: &str| streams.iter().find(|stream| stream["codec_type"] == name);
        let video = kind("video").ok_or_else(|| anyhow!("{} has no video", file.display()))?;
        let size = |key: &str| video[key].as_u64().unwrap_or(0) as u32;
        let (width, height) = (size("width"), size("height"));
        if width == 0 || height == 0 {
            bail!("{} has no picture size", file.display());
        }
        Ok(Probe {
            width,
            height,
            color: ColorSpace {
                // Untagged video is taken for BT.709 whatever its size, as the editor shows it.
                hd: !matches!(video["color_space"].as_str(), Some("smpte170m" | "bt470bg")),
                full_range: video["color_range"] == "pc",
            },
            has_audio: kind("audio").is_some(),
            fps: rate(&video["avg_frame_rate"]).or_else(|| rate(&video["r_frame_rate"])),
            duration: seconds(&parsed),
        })
    }

    /// How long a file is, of any kind, in seconds. None when it does not say.
    pub fn duration(&self, file: &Path) -> Result<Option<f64>> {
        Ok(seconds(&self.describe(file)?))
    }

    /// The sound as mono samples, from the recording's start. Empty when it has none.
    pub fn read_sound(&self, file: &Path, rate: usize) -> Result<Vec<f32>> {
        let output = self
            .command()
            .arg("-i")
            .arg(file)
            .args(["-vn", "-sn", "-map", "0:a:0?"])
            // Sound that starts late stays late, and gaps in it stay gaps.
            .args(["-af", "aresample=async=1:first_pts=0", "-ac", "1"])
            .args(["-ar", &rate.to_string(), "-f", "f32le", "pipe:1"])
            .stdin(Stdio::null())
            .output()
            .context("FFmpeg did not start")?;
        if !output.status.success() {
            // Having nothing to map is not a fault.
            if self.probe_streams(file)?.iter().all(|kind| kind != "audio") {
                return Ok(Vec::new());
            }
            bail!(
                "{} cannot be heard: {}",
                file.display(),
                last_lines(&output.stderr)
            );
        }
        Ok(output
            .stdout
            .as_chunks()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect())
    }

    /// The first encoder that really encodes here: being listed does not mean the GPU has it.
    pub fn encoder(&self) -> Result<&'static str> {
        if let Some(wanted) = std::env::var("SCREENFORGE_ENCODER")
            .ok()
            .filter(|n| !n.is_empty())
        {
            return ENCODERS
                .iter()
                .copied()
                .find(|name| *name == wanted)
                .ok_or_else(|| anyhow!("{wanted} is not one of {}", ENCODERS.join(", ")));
        }
        ENCODERS
            .iter()
            .copied()
            .find(|name| {
                let mut arguments: Vec<&str> = device_arguments(name).to_vec();
                arguments.extend(["-f", "lavfi", "-i", "color=s=640x360:r=30:d=0.1"]);
                if *name == "h264_vaapi" {
                    arguments.extend(["-vf", "format=nv12,hwupload"]);
                }
                arguments.extend(["-c:v", name, "-f", "null", "-"]);
                self.run(&arguments).is_ok()
            })
            .context("FFmpeg has no H.264 encoder that works here")
    }

    /// Reads `count` frames of `segment` at `fps`, starting `start` seconds into the recording.
    pub fn read_frames(
        &self,
        file: &Path,
        start: f64,
        speed: f64,
        fps: f64,
        count: u64,
    ) -> Result<Reader> {
        // Start a little early: the frame showing at `start` began before it. Then keep, for each
        // output frame, the last recorded one that had begun.
        let early = start.min(1.0);
        let filter = format!(
            "setpts=(PTS-{early:.6}/TB)/{speed:.6},fps={fps}:start_time=0:round=up,\
             tpad=stop_mode=clone:stop=-1"
        );
        let mut child = self
            .command()
            // The GPU decodes where it can; FFmpeg falls back to the CPU by itself.
            .args([
                "-hwaccel",
                "auto",
                "-ss",
                &format!("{:.6}", start - early),
                "-i",
            ])
            .arg(file)
            .args([
                "-an",
                "-sn",
                "-vf",
                &filter,
                "-frames:v",
                &count.to_string(),
            ])
            .args(["-pix_fmt", "nv12", "-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("FFmpeg did not start")?;
        let errors = drain(&mut child);
        Ok(Reader { child, errors })
    }

    /// Starts an encoder that keeps up with a recording: NV12 pictures on its standard input and,
    /// with sound, samples on a pipe of their own.
    pub fn record(&self, plan: &RecordPlan) -> Result<Recorder> {
        let mut command = self.command();
        command.args(device_arguments(plan.encoder));
        // What comes is known, so there is nothing to look for in it.
        command.args(["-probesize", "32", "-analyzeduration", "0"]);
        command.args(["-f", "rawvideo", "-pix_fmt", "nv12"]);
        command.args(["-color_range", "tv", "-colorspace", "bt709"]);
        command.args(["-color_primaries", "bt709", "-color_trc", "bt709"]);
        command.args(["-s", &format!("{}x{}", plan.width, plan.height)]);
        command.args(["-r", &plan.fps.to_string(), "-thread_queue_size", "64"]);
        command.args(["-i", "pipe:0"]);
        let sound = match plan.sound {
            Some(sound) => {
                let (from, to) = std::io::pipe()?;
                hand_down(&mut command, &from);
                command.args(["-probesize", "32", "-analyzeduration", "0"]);
                command.args(["-f", "f32le", "-ar", &sound.rate.to_string()]);
                command.args(["-ac", &sound.channels.to_string()]);
                command.args(["-thread_queue_size", "1024"]);
                command.args(["-i", &format!("pipe:{}", from.as_raw_fd())]);
                command.args(["-map", "0:v", "-map", "1:a", "-c:a", "aac", "-b:a", "192k"]);
                Some((from, to))
            }
            None => None,
        };
        if plan.encoder == "h264_vaapi" {
            command.args(["-vf", "hwupload"]);
        }
        command.args(["-c:v", plan.encoder]);
        command.args(live_arguments(plan.encoder));
        // A picture that stands alone each second, so the editor can jump about in it.
        command.args(["-g", &plan.fps.round().to_string(), "-bf", "0"]);
        command.args(["-color_range", "tv", "-colorspace", "bt709"]);
        command.args(["-color_primaries", "bt709", "-color_trc", "bt709"]);
        // Readable as far as it got if the computer stops, and an ordinary file at the end.
        command.args([
            "-movflags",
            "+hybrid_fragmented+delay_moov",
            "-frag_duration",
            "2000000",
        ]);
        command.arg("-y").arg(&plan.output);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("FFmpeg did not start")?;
        let errors = drain(&mut child);
        let pictures = child.stdin.take().context("FFmpeg takes no pictures")?;
        widen(&pictures);
        Ok(Recorder {
            child,
            errors,
            pictures: Some(pictures),
            sound: sound.map(|(_, to)| to),
        })
    }

    /// Starts the encoder, which takes NV12 frames on its standard input.
    pub fn write_video(&self, plan: &WritePlan) -> Result<Writer> {
        let mut command = self.command();
        command.args(device_arguments(plan.encoder));
        command.args(["-f", "rawvideo", "-pix_fmt", "nv12"]);
        command.args(["-color_range", "tv", "-colorspace", "bt709"]);
        command.args(["-color_primaries", "bt709", "-color_trc", "bt709"]);
        command.args(["-s", &format!("{}x{}", plan.width, plan.height)]);
        command.args([
            "-r",
            &plan.fps.to_string(),
            "-thread_queue_size",
            "64",
            "-i",
            "pipe:0",
        ]);
        if let Some(audio) = &plan.audio {
            command.arg("-i").arg(&audio.file);
            command.args([
                "-filter_complex",
                &audio.filter,
                "-map",
                "0:v",
                "-map",
                "[audio]",
            ]);
            command.args(["-c:a", "aac", "-b:a", &format!("{}k", plan.audio_kbps)]);
        }
        if plan.encoder == "h264_vaapi" {
            command.args(["-vf", "hwupload"]);
        }
        command.args(["-c:v", plan.encoder]);
        command.args(encoder_arguments(plan.encoder, plan.quality));
        command.args(["-color_range", "tv", "-colorspace", "bt709"]);
        command.args(["-color_primaries", "bt709", "-color_trc", "bt709"]);
        command
            .args(["-movflags", "+faststart", "-y"])
            .arg(&plan.output);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("FFmpeg did not start")?;
        let errors = drain(&mut child);
        let input = child.stdin.take();
        Ok(Writer {
            child,
            input,
            errors,
        })
    }
}

/// Lets the process that `command` starts have `pipe`, under its number here.
fn hand_down(command: &mut Command, pipe: &impl AsRawFd) {
    let fd = pipe.as_raw_fd();
    // SAFETY: `fcntl` may be called between fork and exec, and the descriptor is the child's own
    // copy of one that stays open until the process has started.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Makes a pipe hold more, so that a whole picture takes fewer turns to pass.
fn widen(pipe: &impl AsRawFd) {
    // SAFETY: a descriptor that is open; being refused the size changes nothing.
    unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETPIPE_SZ, 1024 * 1024) };
}

/// Settings that keep up with what happens as it happens, at a quality to edit from.
fn live_arguments(encoder: &str) -> &'static [&'static str] {
    match encoder {
        "h264_nvenc" => &[
            "-preset", "p4", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0",
        ],
        "h264_vaapi" => &["-qp", "20"],
        "libx264" => &["-preset", "superfast", "-tune", "zerolatency", "-crf", "18"],
        _ => &["-b:v", "24M"],
    }
}

/// A rate such as "30000/1001".
fn rate(value: &Value) -> Option<f64> {
    let (count, per) = value.as_str()?.split_once('/')?;
    let rate = count.parse::<f64>().ok()? / per.parse::<f64>().ok()?;
    (rate.is_finite() && rate > 0.0).then_some(rate)
}

fn seconds(described: &Value) -> Option<f64> {
    let seconds = described["format"]["duration"].as_str()?.parse().ok()?;
    (seconds > 0.0).then_some(seconds)
}

/// What the encoder needs before its input.
fn device_arguments(encoder: &str) -> &'static [&'static str] {
    match encoder {
        "h264_vaapi" => &["-vaapi_device", "/dev/dri/renderD128"],
        _ => &[],
    }
}

fn encoder_arguments(encoder: &str, quality: Quality) -> Vec<String> {
    let level = |fast: u32, balanced: u32, high: u32| {
        match quality {
            Quality::Fast => fast,
            Quality::Balanced => balanced,
            Quality::High => high,
        }
        .to_string()
    };
    let list = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    match encoder {
        "h264_nvenc" => {
            let mut arguments = list(&["-rc", "vbr", "-b:v", "0", "-bf", "2"]);
            arguments.extend(list(&["-preset", &format!("p{}", level(3, 5, 6))]));
            arguments.extend(list(&["-cq", &level(29, 23, 18)]));
            arguments
        }
        "h264_vaapi" => list(&["-qp", &level(28, 23, 18)]),
        "libx264" => {
            let preset = match quality {
                Quality::Fast => "veryfast",
                Quality::Balanced => "fast",
                Quality::High => "medium",
            };
            list(&["-preset", preset, "-crf", &level(27, 22, 17)])
        }
        _ => list(&["-b:v", &format!("{}M", level(5, 10, 20))]),
    }
}

/// FFmpeg's complaints, collected so a full pipe can never stop it.
type Errors = std::thread::JoinHandle<Vec<u8>>;

fn drain(child: &mut Child) -> Option<Errors> {
    let mut pipe = child.stderr.take()?;
    std::thread::Builder::new()
        .name("sf-ffmpeg-log".into())
        .spawn(move || {
            let mut text = Vec::new();
            let _ = pipe.read_to_end(&mut text);
            text
        })
        .ok()
}

fn last_lines(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let lines: Vec<_> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}

fn complaint(errors: Option<Errors>) -> String {
    errors
        .and_then(|thread| thread.join().ok())
        .map(|text| last_lines(&text))
        .unwrap_or_default()
}

pub struct Reader {
    child: Child,
    errors: Option<Errors>,
}

impl Reader {
    /// Fills `frame` with the next picture. `false` at the end.
    pub fn next(&mut self, frame: &mut [u8]) -> Result<bool> {
        let pipe = self
            .child
            .stdout
            .as_mut()
            .context("the reader was closed")?;
        let mut filled = 0;
        while filled < frame.len() {
            match pipe.read(&mut frame[filled..])? {
                0 if filled == 0 => return Ok(false),
                0 => bail!("the recording ended in the middle of a frame"),
                count => filled += count,
            }
        }
        Ok(true)
    }

    /// Why it ended, when it ended early.
    pub fn failure(mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        complaint(self.errors.take())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct WritePlan {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub encoder: &'static str,
    pub quality: Quality,
    pub audio: Option<Audio>,
    pub audio_kbps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Samples {
    pub rate: u64,
    pub channels: u64,
}

pub struct RecordPlan {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub encoder: &'static str,
    /// Sound as 32-bit floating point samples.
    pub sound: Option<Samples>,
}

/// An encoder at work. What it takes is taken from it once, by the threads that feed it.
pub struct Recorder {
    child: Child,
    errors: Option<Errors>,
    pub pictures: Option<ChildStdin>,
    pub sound: Option<PipeWriter>,
}

impl Recorder {
    /// Waits for the file, once nothing feeds it any more.
    pub fn finish(mut self) -> Result<()> {
        drop(self.pictures.take());
        drop(self.sound.take());
        let status = self.child.wait()?;
        let said = complaint(self.errors.take());
        if !status.success() {
            bail!("FFmpeg could not write the recording: {said}");
        }
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Writer {
    child: Child,
    input: Option<ChildStdin>,
    errors: Option<Errors>,
}

impl Writer {
    pub fn input(&mut self) -> Result<&mut ChildStdin> {
        self.input.as_mut().context("the encoder was closed")
    }

    /// Ends the video and waits for the file.
    pub fn finish(mut self) -> Result<()> {
        drop(self.input.take());
        let status = self.child.wait()?;
        let said = complaint(self.errors.take());
        if !status.success() {
            bail!("FFmpeg could not write the video: {said}");
        }
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.input.take().is_some() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// The recording's sound, cut and sped up like its picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub file: PathBuf,
    pub filter: String,
}

impl Audio {
    pub fn plan(project: &Project, probe: &Probe) -> Option<Self> {
        let file = match &project.result.audio_path {
            Some(path) => PathBuf::from(path),
            None if probe.has_audio => PathBuf::from(&project.result.file_path),
            None => return None,
        };
        let filter = audio_filter(&project.segments())?;
        Some(Self { file, filter })
    }
}

/// Sound of every segment in order, with silence where there is none.
fn audio_filter(segments: &[MediaSegment]) -> Option<String> {
    if !segments.iter().any(|segment| segment.audio_enabled) {
        return None;
    }
    let mut chains = Vec::new();
    let mut at = 0.0;
    let silence = |chains: &mut Vec<String>, length: f64| {
        let label = format!("[p{}]", chains.len());
        chains.push(format!(
            "anullsrc=r=48000:cl=stereo,atrim=duration={length:.6}{label}"
        ));
    };
    for segment in segments {
        // Overlapping segments show the earlier one until it ends.
        let start = segment.timeline_start.max(at);
        let length = segment.timeline_end - start;
        if length <= 1e-4 {
            continue;
        }
        if start - at > 1e-4 {
            silence(&mut chains, start - at);
        }
        if segment.audio_enabled {
            let (from, to) = (segment.source_at(start), segment.source_end);
            let label = format!("[p{}]", chains.len());
            chains.push(format!(
                "[1:a]atrim=start={from:.6}:end={to:.6},asetpts=PTS-STARTPTS,{}\
                 aresample=48000,aformat=channel_layouts=stereo,apad,atrim=duration={length:.6}\
                 {label}",
                tempo(segment.speed)
            ));
        } else {
            silence(&mut chains, length);
        }
        at = segment.timeline_end;
    }
    let inputs: String = (0..chains.len())
        .map(|index| format!("[p{index}]"))
        .collect();
    let count = chains.len();
    Some(format!(
        "{};{inputs}concat=n={count}:v=0:a=1[audio]",
        chains.join(";")
    ))
}

/// `atempo` takes 0.5 to 2 well, so larger changes are made in steps.
fn tempo(speed: f64) -> String {
    let mut left = speed;
    let mut steps = String::new();
    while left > 2.0 {
        steps.push_str("atempo=2,");
        left /= 2.0;
    }
    while left < 0.5 {
        steps.push_str("atempo=0.5,");
        left /= 0.5;
    }
    if (left - 1.0).abs() > 1e-6 {
        steps.push_str(&format!("atempo={left:.6},"));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(start: f64, end: f64, speed: f64, audio: bool) -> MediaSegment {
        MediaSegment {
            timeline_start: start,
            timeline_end: end,
            source_start: start,
            source_end: start + (end - start) * speed,
            speed,
            audio_enabled: audio,
            ..MediaSegment::whole_recording(0.0)
        }
    }

    #[test]
    fn sound_keeps_its_place_around_gaps() {
        let filter =
            audio_filter(&[segment(1.0, 2.0, 1.0, true), segment(2.0, 3.0, 1.0, false)]).unwrap();
        assert!(filter.starts_with("anullsrc=r=48000:cl=stereo,atrim=duration=1.000000[p0];[1:a]"));
        assert!(filter.ends_with("[p0][p1][p2]concat=n=3:v=0:a=1[audio]"));
        assert_eq!(audio_filter(&[segment(0.0, 1.0, 1.0, false)]), None);
    }

    #[test]
    fn rates_and_lengths_are_read_from_ffprobe() {
        use serde_json::json;
        assert_eq!(rate(&json!("60/1")), Some(60.0));
        assert!((rate(&json!("30000/1001")).unwrap() - 29.97).abs() < 0.001);
        assert_eq!(rate(&json!("0/0")), None);
        assert_eq!(rate(&json!(null)), None);
        assert_eq!(
            seconds(&json!({ "format": { "duration": "2.5" } })),
            Some(2.5)
        );
        assert_eq!(seconds(&json!({ "format": { "duration": "N/A" } })), None);
    }

    #[test]
    fn large_speed_changes_are_made_in_steps() {
        assert_eq!(tempo(1.0), "");
        assert_eq!(tempo(4.0), "atempo=2,atempo=2.000000,");
        assert_eq!(tempo(0.25), "atempo=0.5,atempo=0.500000,");
    }
}
