//! Captions a recording: `screenforge-captions RECORDING`.
//!
//! `screenforge-captions engine` is what the app and this program itself run to do the work.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use screenforge_captions::engine;
use screenforge_captions::{Device, Model, Request, Stage, transcribe};

const HELP: &str = "\
Captions a recording, on this machine.

    screenforge-captions RECORDING [--model tiny|base|small|medium] [--language CODE|auto]
                         [--models FOLDER] [--cpu] [--json]

Prints SubRip subtitles, or with --json the words and when each is said. A model is downloaded the
first time it is used.";

fn main() {
    if let Err(error) = start() {
        if std::env::args().nth(1).as_deref() == Some("engine") {
            let message = format!("{error:#}");
            println!(
                "{}",
                serde_json::json!({ "event": "failed", "message": message })
            );
        } else {
            eprintln!("{error:#}");
        }
        std::process::exit(1);
    }
}

fn start() -> Result<()> {
    let mut arguments = std::env::args().skip(1).peekable();
    let engine_mode = arguments.next_if(|first| first == "engine").is_some();
    let mut file = None;
    let mut model = None;
    let mut models = None;
    let mut language = None;
    let (mut cpu, mut json) = (false, false);
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .with_context(|| format!("{argument} what?"))
        };
        match argument.as_str() {
            "--model" => model = Some(value()?),
            "--models" => models = Some(PathBuf::from(value()?)),
            "--language" => language = Some(value()?),
            "--cpu" => cpu = true,
            "--json" => json = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            other if other.starts_with('-') => bail!("{other} is not an option\n\n{HELP}"),
            other => file = Some(PathBuf::from(other)),
        }
    }
    let language = language.as_deref().filter(|code| *code != "auto");
    if engine_mode {
        let model = model.context("--model is missing")?;
        return engine::run(&engine::Options {
            model: Path::new(&model),
            language,
            cpu,
        });
    }

    let file = file.context(HELP)?;
    let name = model.unwrap_or_else(|| "base".into());
    let model = Model::parse(&name).with_context(|| format!("{name} is not a model"))?;
    let models = models.unwrap_or_else(screenforge_core::paths::models_dir);
    let request = Request {
        recording: &file,
        model,
        language,
        models: &models,
        device: if cpu { Device::Cpu } else { Device::Gpu },
    };
    let mut last = (Stage::Model, 101);
    let transcript = transcribe(&request, &AtomicBool::new(false), &mut |stage, done| {
        let now = (stage, (done * 100.0) as u32);
        if now != last {
            last = now;
            let doing = match stage {
                Stage::Model => "Downloading the model",
                Stage::Transcribing => "Listening",
            };
            eprint!("\r{doing}: {}%   ", now.1);
        }
    })?;
    eprintln!("\n{} on {}", transcript.language, transcript.device);
    if json {
        println!("{}", serde_json::to_string(&transcript.captions)?);
        return Ok(());
    }
    for (index, caption) in transcript.captions.iter().enumerate() {
        println!(
            "{}\n{} --> {}\n{}\n",
            index + 1,
            stamp(caption.start),
            stamp(caption.end),
            caption.text
        );
    }
    Ok(())
}

fn stamp(seconds: f64) -> String {
    let all = (seconds * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        all / 3_600_000,
        all / 60_000 % 60,
        all / 1000 % 60,
        all % 1000
    )
}
