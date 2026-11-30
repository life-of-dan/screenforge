//! FFmpeg, as processes: one reads the recording, one writes the video.

use std::ffi::OsString;
use std::io::{PipeReader, PipeWriter, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use screenforge_core::project::{MediaSegment, Project};
use serde::Deserialize;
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
/// Those for WebM, which has no H.264.
const WEBM_ENCODERS: &[&str] = &["av1_nvenc", "vp9_vaapi", "libvpx-vp9"];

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
        self.first_working(ENCODERS)
            .context("FFmpeg has no H.264 encoder that works here")
    }

    /// The same for WebM.
    pub fn webm_encoder(&self) -> Result<&'static str> {
        self.first_working(WEBM_ENCODERS)
            .context("FFmpeg has no WebM encoder that works here")
    }

    fn first_working(&self, encoders: &[&'static str]) -> Option<&'static str> {
        encoders.iter().copied().find(|name| {
            let mut arguments: Vec<&str> = device_arguments(name).to_vec();
            arguments.extend(["-f", "lavfi", "-i", "color=s=640x360:r=30:d=0.1"]);
            if name.ends_with("_vaapi") {
                arguments.extend(["-vf", "format=nv12,hwupload"]);
            }
            arguments.extend(["-c:v", name, "-f", "null", "-"]);
            self.run(&arguments).is_ok()
        })
    }

    /// Writes a video as a GIF, with the colors that suit it best.
    pub fn write_gif(&self, video: &Path, output: &Path, fps: f64) -> Result<()> {
        let palette = output.with_extension("palette.png");
        let made = (|| {
            let mut first = self.command();
            first.arg("-i").arg(video);
            first.args(["-vf", &format!("fps={fps},palettegen=stats_mode=diff")]);
            first.arg("-y").arg(&palette);
            self.finish(first, &palette)?;
            let mut second = self.command();
            second.arg("-i").arg(video).arg("-i").arg(&palette);
            second.args([
                "-lavfi",
                &format!("fps={fps}[v];[v][1:v]paletteuse=dither=sierra2_4a:diff_mode=rectangle"),
            ]);
            second.args(["-loop", "0", "-f", "gif", "-y"]).arg(output);
            self.finish(second, output)
        })();
        let _ = std::fs::remove_file(palette);
        made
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

    /// Writes two recordings as one, the second fitted to the first.
    pub fn join(&self, plan: &Joined) -> Result<()> {
        let (first, second) = (self.probe(&plan.first)?, self.probe(&plan.second)?);
        let encoder = self.encoder()?;
        let mut command = self.command();
        command.args(device_arguments(encoder));
        for file in [&plan.first, &plan.second] {
            command.args(["-hwaccel", "auto", "-i"]).arg(file);
        }
        command.args([
            "-filter_complex",
            &join_filter(plan, &first, &second, encoder),
        ]);
        command.args(["-map", "[video]", "-map", "[audio]"]);
        command
            .args(["-c:v", encoder])
            .args(live_arguments(encoder));
        command.args(["-g", "60", "-bf", "0", "-c:a", "aac", "-b:a", "192k"]);
        command
            .args(["-movflags", "+faststart", "-y"])
            .arg(&plan.output);
        self.finish(command, &plan.output)
    }

    /// Writes a recording again, for a file that decoders stumble over.
    pub fn write_again(&self, file: &Path, output: &Path) -> Result<()> {
        let encoder = self.encoder()?;
        let mut command = self.command();
        command.args(device_arguments(encoder));
        command.arg("-i").arg(file);
        if encoder == "h264_vaapi" {
            command.args(["-vf", "format=nv12,hwupload"]);
        } else {
            command.args(["-vf", "format=nv12,setsar=1"]);
        }
        command
            .args(["-c:v", encoder])
            .args(live_arguments(encoder));
        command.args(["-g", "60", "-bf", "0", "-c:a", "aac", "-b:a", "192k"]);
        command.args(["-movflags", "+faststart", "-y"]).arg(output);
        self.finish(command, output)
    }

    /// Writes a smaller copy of a recording, for a player that cannot keep up with it. It has a
    /// picture to begin at every quarter of a second, so that any moment is found fast.
    pub fn write_preview(&self, file: &Path, size: (u32, u32), output: &Path) -> Result<()> {
        let encoder = self.encoder()?;
        let on_gpu = encoder == "h264_nvenc"
            && self
                .write_smaller(file, size, output, encoder, true)
                .is_ok();
        if on_gpu {
            return Ok(());
        }
        // The decoder has no such format, or there is no such GPU.
        self.write_smaller(file, size, output, encoder, false)
    }

    fn write_smaller(
        &self,
        file: &Path,
        (width, height): (u32, u32),
        output: &Path,
        encoder: &str,
        on_gpu: bool,
    ) -> Result<()> {
        let mut command = self.command();
        command.args(device_arguments(encoder));
        let filter = if on_gpu {
            command.args(["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"]);
            format!("scale_cuda={width}:{height}:format=nv12")
        } else {
            command.args(["-hwaccel", "auto"]);
            let upload = if encoder == "h264_vaapi" {
                ",hwupload"
            } else {
                ""
            };
            format!("scale={width}:{height}:flags=bilinear,format=nv12{upload}")
        };
        command.arg("-i").arg(file);
        command.args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &filter]);
        // Every picture stays at its time.
        command.args(["-fps_mode", "passthrough", "-c:v", encoder]);
        command.args(encoder_arguments(encoder, Quality::Fast));
        command.args(["-g", "15", "-bf", "0", "-c:a", "aac", "-b:a", "192k"]);
        command
            .args(["-movflags", "+faststart", "-f", "mp4", "-y"])
            .arg(output);
        self.finish(command, output)
    }

    /// Runs a command that writes a file, and leaves none when it fails.
    fn finish(&self, mut command: Command, output: &Path) -> Result<()> {
        let done = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
            .context("FFmpeg did not start")?;
        if !done.status.success() {
            let _ = std::fs::remove_file(output);
            bail!("FFmpeg: {}", last_lines(&done.stderr));
        }
        Ok(())
    }

    /// Reads a camera: NV12 pictures of `size`, and small JPEGs to show.
    pub fn read_camera(&self, device: &str, size: (u32, u32), fps: f64) -> Result<CameraReader> {
        let mut command = self.command();
        match device.strip_prefix("lavfi:") {
            Some(source) => command.args(["-re", "-f", "lavfi", "-i", source]),
            None => command
                .args(["-f", "v4l2", "-framerate", &fps.to_string()])
                .args(["-video_size", &format!("{}x{}", size.0, size.1)])
                .args(["-i", device]),
        };
        let (small, to) = std::io::pipe()?;
        hand_down(&mut command, &to);
        let (width, height) = size;
        // Cameras that have no such size send another, which is cut to this one's shape.
        command.args([
            "-filter_complex",
            &format!(
                "[0:v]fps={fps},scale={width}:{height}:force_original_aspect_ratio=increase,\
             crop={width}:{height},split[a][b];[a]format=nv12[full];[b]fps=15,scale=480:-2[small]"
            ),
        ]);
        command.args(["-map", "[full]", "-f", "rawvideo", "pipe:1"]);
        command.args(["-map", "[small]", "-q:v", "5", "-f", "mjpeg"]);
        command.arg(format!("pipe:{}", to.as_raw_fd()));
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("FFmpeg did not start")?;
        let errors = drain(&mut child);
        let pictures = child.stdout.take();
        Ok(CameraReader {
            child,
            errors,
            pictures,
            small: Some(small),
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
            for file in &audio.files {
                command.arg("-i").arg(file);
            }
            command.args([
                "-filter_complex",
                &audio.filter,
                "-map",
                "0:v",
                "-map",
                "[audio]",
            ]);
            let codec = match plan.kind {
                Kind::WebM => "libopus",
                Kind::Mp4 => "aac",
            };
            command.args(["-c:a", codec, "-b:a", &format!("{}k", plan.audio_kbps)]);
        }
        if plan.encoder.ends_with("_vaapi") {
            command.args(["-vf", "hwupload"]);
        }
        command.args(["-c:v", plan.encoder]);
        command.args(encoder_arguments(plan.encoder, plan.quality));
        command.args(["-color_range", "tv", "-colorspace", "bt709"]);
        command.args(["-color_primaries", "bt709", "-color_trc", "bt709"]);
        if plan.kind == Kind::Mp4 {
            command.args(["-movflags", "+faststart"]);
        }
        command.arg("-y").arg(&plan.output);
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
        "h264_vaapi" | "vp9_vaapi" => &["-vaapi_device", "/dev/dri/renderD128"],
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
        "av1_nvenc" => {
            let mut arguments = list(&["-rc", "vbr", "-b:v", "0"]);
            arguments.extend(list(&["-preset", &format!("p{}", level(3, 5, 6))]));
            arguments.extend(list(&["-cq", &level(38, 32, 26)]));
            arguments
        }
        "vp9_vaapi" => list(&["-global_quality", &level(120, 90, 60)]),
        "libvpx-vp9" => {
            let mut arguments = list(&["-b:v", "0", "-row-mt", "1", "-deadline", "good"]);
            arguments.extend(list(&["-cpu-used", &level(6, 4, 2)]));
            arguments.extend(list(&["-crf", &level(40, 33, 26)]));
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

/// Which kind of file a video is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// MP4 or MOV, by the output's name.
    Mp4,
    WebM,
}

pub struct WritePlan {
    pub output: PathBuf,
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub encoder: &'static str,
    pub quality: Quality,
    pub audio: Option<Audio>,
    pub audio_kbps: u32,
}

/// A part of a picture, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct PixelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub struct Joined {
    pub first: PathBuf,
    pub second: PathBuf,
    /// The part of the second that counts.
    pub second_crop: Option<PixelRect>,
    /// The part of the first that shows, which the second is fitted into.
    pub target: Option<PixelRect>,
    pub output: PathBuf,
}

fn join_filter(plan: &Joined, first: &Probe, second: &Probe, encoder: &str) -> String {
    let (width, height) = (first.width & !1, first.height & !1);
    let fps = first.fps.unwrap_or(60.0).clamp(1.0, 120.0);
    let whole = |rect: PixelRect| {
        [rect.x, rect.y, rect.width, rect.height].map(|value| value.round().max(0.0) as u64)
    };
    let fit = |w: u64, h: u64| {
        format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
        )
    };
    let crop = plan
        .second_crop
        .map(whole)
        .map_or(String::new(), |[x, y, w, h]| {
            format!("crop={w}:{h}:{x}:{y}:exact=1,")
        });
    let place = match plan.target.map(whole) {
        // Not rounded to the color grid's even places while it is put there.
        Some([x, y, w, h]) if w > 0 && h > 0 => {
            format!("format=yuv444p,{},pad={width}:{height}:{x}:{y}", fit(w, h))
        }
        _ => fit(width.into(), height.into()),
    };
    let last = if encoder == "h264_vaapi" {
        "nv12,hwupload"
    } else {
        "nv12"
    };
    let sound = |input: usize, probe: &Probe| {
        let length = probe.duration.unwrap_or(0.0);
        let source = if probe.has_audio {
            format!("[{input}:a:0]aresample=48000:async=1:first_pts=0,")
        } else {
            "anullsrc=r=48000:cl=stereo,".to_owned()
        };
        // As long as the picture, so the second's sound starts with its picture.
        format!(
            "{source}aformat=sample_fmts=fltp:channel_layouts=stereo,apad,\
             atrim=duration={length:.6},asetpts=PTS-STARTPTS[a{input}]"
        )
    };
    format!(
        "[0:v]fps={fps},scale={width}:{height},setsar=1,format=yuv420p[v0];\
         [1:v]{crop}fps={fps},{place},setsar=1,format=yuv420p[v1];{};{};\
         [v0][a0][v1][a1]concat=n=2:v=1:a=1[joined][audio];[joined]format={last}[video]",
        sound(0, first),
        sound(1, second),
    )
}

/// A camera being read. Its outputs are taken once, by the threads that read them.
pub struct CameraReader {
    child: Child,
    errors: Option<Errors>,
    pub pictures: Option<ChildStdout>,
    pub small: Option<PipeReader>,
}

impl CameraReader {
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Why it ended.
    pub fn failure(&mut self) -> String {
        self.stop();
        complaint(self.errors.take())
    }
}

impl Drop for CameraReader {
    fn drop(&mut self) {
        self.stop();
    }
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

/// The video's sound: the recording's, cut and sped up like its picture, with music and clicks.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub files: Vec<PathBuf>,
    /// What to do with them, as inputs 1 and on, to come to `[audio]`.
    pub filter: String,
}

/// Music under the video.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Music {
    file_path: PathBuf,
    /// Where in the file it begins.
    start_time: f64,
    timeline_start: f64,
    timeline_end: f64,
    fit_to_video: bool,
    volume: f64,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            file_path: PathBuf::new(),
            start_time: 0.0,
            timeline_start: 0.0,
            timeline_end: 0.0,
            fit_to_video: false,
            volume: 1.0,
        }
    }
}

impl Audio {
    /// `clicks` is a sound file as long as the video. None when there is nothing to hear.
    pub fn plan(project: &Project, probe: &Probe, clicks: Option<&Path>) -> Option<Self> {
        let recorded = match &project.result.audio_path {
            Some(path) => Some(PathBuf::from(path)),
            None if probe.has_audio => Some(PathBuf::from(&project.result.file_path)),
            None => None,
        };
        let music: Vec<Music> = project
            .extra
            .get("musicClips")
            .and_then(|clips| serde_json::from_value(clips.clone()).ok())
            .unwrap_or_default();
        Self::mix(
            recorded,
            &project.segments(),
            &music,
            clicks,
            project.timeline_duration(),
        )
    }

    fn mix(
        recorded: Option<PathBuf>,
        segments: &[MediaSegment],
        music: &[Music],
        clicks: Option<&Path>,
        length: f64,
    ) -> Option<Self> {
        let mut files = Vec::new();
        let mut chains = Vec::new();
        let voice = recorded.and_then(|file| Some((file, audio_filter(segments)?)));
        if let Some((file, filter)) = voice {
            files.push(file);
            chains.push(format!("{filter}[t0]"));
        }
        for clip in music {
            let end = if clip.fit_to_video {
                length
            } else {
                clip.timeline_end.min(length)
            };
            let lasts = end - clip.timeline_start;
            if lasts <= 0.01 || !clip.file_path.is_file() {
                continue;
            }
            files.push(clip.file_path.clone());
            // Over and over until it ends.
            chains.push(format!(
                "[{}:a:0]atrim=start={:.6},asetpts=PTS-STARTPTS,aresample=48000,\
                 aformat=sample_fmts=fltp:channel_layouts=stereo,aloop=loop=-1:size=2147483647,\
                 atrim=duration={lasts:.6},volume={:.6},adelay={}:all=1[t{}]",
                files.len(),
                clip.start_time.max(0.0),
                clip.volume.clamp(0.001, 1.0),
                (clip.timeline_start.max(0.0) * 1000.0).round(),
                chains.len(),
            ));
        }
        if let Some(clicks) = clicks {
            files.push(clicks.to_owned());
            chains.push(format!(
                "[{}:a:0]aformat=sample_fmts=fltp:channel_layouts=stereo[t{}]",
                files.len(),
                chains.len()
            ));
        }
        let filter = match chains.len() {
            0 => return None,
            1 => format!("{};[t0]anull[audio]", chains[0]),
            count => {
                let inputs: String = (0..count).map(|index| format!("[t{index}]")).collect();
                format!(
                    "{};{inputs}amix=inputs={count}:normalize=0:dropout_transition=0,\
                     apad,atrim=duration={length:.6}[audio]",
                    chains.join(";")
                )
            }
        };
        Some(Self { files, filter })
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
        "{};{inputs}concat=n={count}:v=0:a=1",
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
    fn a_second_recording_is_fitted_to_the_first() {
        let probe = |width, height, has_audio| Probe {
            width,
            height,
            color: ColorSpace {
                hd: true,
                full_range: false,
            },
            has_audio,
            fps: Some(60.0),
            duration: Some(2.0),
        };
        let rect = |x, y, width, height| {
            Some(PixelRect {
                x,
                y,
                width,
                height,
            })
        };
        let mut plan = Joined {
            first: "a".into(),
            second: "b".into(),
            second_crop: None,
            target: None,
            output: "c".into(),
        };
        let (first, second) = (probe(1921, 1080, true), probe(800, 600, false));
        let filter = join_filter(&plan, &first, &second, "libx264");
        assert!(filter.contains("[1:v]fps=60,scale=1920:1080:force"));
        assert!(filter.contains("[0:a:0]") && filter.contains("anullsrc"));
        plan.second_crop = rect(1.0, 2.0, 300.4, 200.0);
        plan.target = rect(10.0, 20.0, 960.0, 540.0);
        let filter = join_filter(&plan, &first, &second, "libx264");
        assert!(filter.contains("[1:v]crop=300:200:1:2:exact=1,fps"));
        assert!(filter.contains("pad=1920:1080:10:20"));
    }

    #[test]
    fn sound_keeps_its_place_around_gaps() {
        let filter =
            audio_filter(&[segment(1.0, 2.0, 1.0, true), segment(2.0, 3.0, 1.0, false)]).unwrap();
        assert!(filter.starts_with("anullsrc=r=48000:cl=stereo,atrim=duration=1.000000[p0];[1:a]"));
        assert!(filter.ends_with("[p0][p1][p2]concat=n=3:v=0:a=1"));
        assert_eq!(audio_filter(&[segment(0.0, 1.0, 1.0, false)]), None);
    }

    #[test]
    fn music_and_clicks_are_mixed_with_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.mp3");
        std::fs::write(&song, "x").unwrap();
        let music = Music {
            file_path: song.clone(),
            start_time: 2.0,
            timeline_start: 1.5,
            timeline_end: 9.0,
            volume: 0.5,
            ..Music::default()
        };
        let gone = Music {
            file_path: "/no/such/song.mp3".into(),
            ..music.clone()
        };
        let segments = [segment(0.0, 4.0, 1.0, true)];
        let audio = Audio::mix(
            Some("/voice.mp4".into()),
            &segments,
            &[music, gone],
            Some(Path::new("/clicks.wav")),
            4.0,
        )
        .unwrap();
        assert_eq!(
            audio.files,
            [Path::new("/voice.mp4"), &song, Path::new("/clicks.wav")]
        );
        assert!(audio.filter.contains("[2:a:0]atrim=start=2.000000"));
        assert!(
            audio
                .filter
                .contains("atrim=duration=2.500000,volume=0.500000,adelay=1500:all=1")
        );
        assert!(audio.filter.contains("[3:a:0]") && audio.filter.contains("amix=inputs=3"));
        // The recording alone is not mixed with anything.
        let alone = Audio::mix(Some("/voice.mp4".into()), &segments, &[], None, 4.0).unwrap();
        assert!(alone.filter.ends_with("[t0];[t0]anull[audio]"));
        assert_eq!(Audio::mix(None, &segments, &[], None, 4.0), None);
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
