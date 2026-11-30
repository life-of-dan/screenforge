//! Runs the engine over a recording's sound.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use screenforge_media::Ffmpeg;

use crate::models::Model;
use crate::protocol::{Event, RATE, Segment};
use crate::words::{Caption, captions};

pub struct Request<'a> {
    pub recording: &'a Path,
    pub model: Model,
    /// A code such as `en`. None finds out.
    pub language: Option<&'a str>,
    pub models: &'a Path,
    pub device: Device,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Device {
    /// The GPU, and the CPU when that fails.
    #[default]
    Gpu,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Downloading or loading the model.
    Model,
    Transcribing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub captions: Vec<Caption>,
    pub language: String,
    /// What it ran on.
    pub device: String,
}

/// What the recording says. `progress` is 0 to 1 within each stage.
pub fn transcribe(
    request: &Request,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Stage, f32),
) -> Result<Transcript> {
    let samples = Ffmpeg::find()?.read_sound(request.recording, RATE)?;
    if samples.is_empty() {
        bail!("{} has no sound to caption", request.recording.display());
    }
    // Nothing that could be speech: the engine would only make some up.
    if samples.iter().all(|sample| sample.abs() < 0.001) {
        return Ok(Transcript {
            captions: Vec::new(),
            language: request.language.unwrap_or("en").to_owned(),
            device: "none needed".into(),
        });
    }
    let model = request.model.fetch(request.models, cancel, &mut |done| {
        progress(Stage::Model, done)
    })?;

    let heard = listen(&engine()?, &model, &samples, request, cancel, progress)
        .map_err(Failure::into_error)?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_millis() as u64);
    Ok(Transcript {
        captions: captions(&heard.segments, &samples, &heard.language, stamp),
        language: heard.language,
        device: heard.device,
    })
}

/// Runs the engine, again on the CPU when the GPU takes it down.
fn listen(
    engine: &Path,
    model: &Path,
    samples: &[f32],
    request: &Request,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Stage, f32),
) -> Result<Heard, Failure> {
    let mut on = |device| {
        run(
            engine,
            model,
            samples,
            request.language,
            device,
            cancel,
            progress,
        )
    };
    match on(request.device) {
        Err(Failure::Crashed(_)) if request.device == Device::Gpu => on(Device::Cpu),
        outcome => outcome,
    }
}

#[derive(Debug, Default)]
struct Heard {
    segments: Vec<Segment>,
    language: String,
    device: String,
}

#[derive(Debug)]
enum Failure {
    /// The engine ended without saying why: the GPU driver, its memory or the machine's.
    Crashed(String),
    Other(anyhow::Error),
}

impl Failure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Crashed(said) => anyhow!("The caption engine crashed. {said}"),
            Self::Other(error) => error,
        }
    }
}

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Other(error.into())
    }
}

/// `SCREENFORGE_CAPTIONS`, else beside this program.
pub fn engine() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("SCREENFORGE_CAPTIONS").filter(|path| !path.is_empty()) {
        return Ok(path.into());
    }
    let name = format!("screenforge-captions{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe()?.with_file_name(name);
    if !beside.exists() {
        bail!("The caption engine is not installed ({})", beside.display());
    }
    Ok(beside)
}

fn run(
    engine: &Path,
    model: &Path,
    samples: &[f32],
    language: Option<&str>,
    device: Device,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Stage, f32),
) -> Result<Heard, Failure> {
    let mut command = Command::new(engine);
    command.arg("engine").arg("--model").arg(model);
    if let Some(language) = language {
        command.args(["--language", language]);
    }
    if device == Device::Cpu {
        command.arg("--cpu");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("The caption engine did not start")?;
    let mut input = child.stdin.take().context("no way to the engine")?;
    let output = child.stdout.take().context("no way from the engine")?;
    let mut errors = child.stderr.take().context("no way from the engine")?;
    let child = Mutex::new(child);
    let finished = AtomicBool::new(false);

    let (outcome, said) = std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut bytes = Vec::with_capacity(64 * 1024);
            for part in samples.chunks(16 * 1024) {
                bytes.clear();
                bytes.extend(part.iter().flat_map(|sample| sample.to_le_bytes()));
                // It stopped reading; its exit says why.
                if input.write_all(&bytes).is_err() {
                    break;
                }
            }
            drop(input);
        });
        let said = scope.spawn(move || {
            let mut text = Vec::new();
            let _ = errors.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });
        scope.spawn(|| {
            while !finished.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    end(&child);
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let outcome = follow(BufReader::new(output), progress);
        finished.store(true, Ordering::Relaxed);
        if outcome.is_err() {
            end(&child);
        }
        (outcome, said.join().unwrap_or_default())
    });
    let status = child
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .wait()?;

    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("Transcription cancelled").into());
    }
    match outcome? {
        Some(heard) if status.success() => Ok(heard),
        _ => Err(Failure::Crashed(format!(
            "{status}. {}",
            said.lines().last().unwrap_or_default()
        ))),
    }
}

fn end(child: &Mutex<Child>) {
    if let Ok(mut child) = child.lock() {
        let _ = child.kill();
    }
}

/// Reads the engine until it is done. None when it stopped before that.
fn follow(
    output: impl BufRead,
    progress: &mut dyn FnMut(Stage, f32),
) -> Result<Option<Heard>, Failure> {
    let mut heard = Heard::default();
    for line in output.lines() {
        match serde_json::from_str(&line?).context("the caption engine said something odd")? {
            Event::Ready { device } => {
                heard.device = device;
                progress(Stage::Transcribing, 0.0);
            }
            Event::Progress { value } => progress(Stage::Transcribing, value),
            Event::Segment(segment) => heard.segments.push(segment),
            Event::Failed { message } => return Err(anyhow!(message).into()),
            Event::Done { language } => {
                heard.language = language;
                return Ok(Some(heard));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Outcome = Result<Option<Heard>, Failure>;

    fn follow_text(text: &str) -> (Outcome, Vec<(Stage, f32)>) {
        let mut seen = Vec::new();
        let result = follow(text.as_bytes(), &mut |stage, done| seen.push((stage, done)));
        (result, seen)
    }

    #[test]
    fn the_engine_is_followed_to_its_end() {
        let (result, seen) = follow_text(concat!(
            "{\"event\":\"ready\",\"device\":\"GPU\"}\n",
            "{\"event\":\"progress\",\"value\":0.5}\n",
            "{\"event\":\"segment\",\"start\":0.0,\"end\":1.0,\"tokens\":[{\"bytes\":[104],\"end\":1.0}]}\n",
            "{\"event\":\"done\",\"language\":\"en\"}\n",
        ));
        let heard = result.ok().flatten().unwrap();
        assert_eq!(
            (heard.device.as_str(), heard.language.as_str()),
            ("GPU", "en")
        );
        assert_eq!(heard.segments.len(), 1);
        assert_eq!(
            seen,
            [(Stage::Transcribing, 0.0), (Stage::Transcribing, 0.5)]
        );
    }

    /// An engine made of shell commands.
    #[cfg(unix)]
    fn pretend(commands: &str, device: Device, cancel: &AtomicBool) -> Result<Heard, Failure> {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("engine");
        std::fs::write(&path, format!("#!/bin/sh\n{commands}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let request = Request {
            recording: Path::new("unused"),
            model: Model::Tiny,
            language: None,
            models: Path::new("unused"),
            device,
        };
        // More than a pipe holds, so an engine that reads none of it would block the writer.
        let samples = vec![0.0; 100_000];
        listen(
            &path,
            Path::new("model"),
            &samples,
            &request,
            cancel,
            &mut |_, _| {},
        )
    }

    #[cfg(unix)]
    const ONLY_ON_THE_CPU: &str = r#"
        case "$*" in
            *--cpu*) cat >/dev/null
                echo '{"event":"ready","device":"CPU"}'
                echo '{"event":"done","language":"en"}' ;;
            *) echo 'device lost' >&2; kill -ABRT $$ ;;
        esac"#;

    #[cfg(unix)]
    #[test]
    fn a_gpu_that_takes_the_engine_down_is_done_without() {
        let no = AtomicBool::new(false);
        let heard = pretend(ONLY_ON_THE_CPU, Device::Gpu, &no).unwrap();
        assert_eq!(heard.device, "CPU");
        let crash = "echo 'device lost' >&2; exit 3";
        let Err(Failure::Crashed(said)) = pretend(crash, Device::Cpu, &no) else {
            panic!("a crash is not an outcome");
        };
        assert!(said.contains("device lost"), "{said}");
    }

    #[cfg(unix)]
    #[test]
    fn a_fault_the_engine_names_is_not_tried_again() {
        let commands = r#"echo '{"event":"failed","message":"bad model"}'; exit 1"#;
        let failed = pretend(commands, Device::Gpu, &AtomicBool::new(false));
        let said = failed.unwrap_err().into_error().to_string();
        assert_eq!(said, "bad model");
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_ends_the_engine() {
        let cancel = AtomicBool::new(false);
        let started = std::time::Instant::now();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                cancel.store(true, Ordering::Relaxed);
            });
            pretend("exec sleep 30", Device::Gpu, &cancel)
        });
        let said = result.unwrap_err().into_error().to_string();
        assert_eq!(said, "Transcription cancelled");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn an_engine_that_stops_short_has_not_finished() {
        let (result, _) = follow_text("{\"event\":\"ready\",\"device\":\"GPU\"}\n");
        assert!(matches!(result, Ok(None)));
        let (result, _) = follow_text("{\"event\":\"failed\",\"message\":\"no\"}\n");
        assert!(matches!(result, Err(Failure::Other(_))));
    }
}
