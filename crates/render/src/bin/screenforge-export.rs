//! Exports a project from the command line.
//!
//!   screenforge-export project.json video.mp4|.mov|.webm|.gif [720p|1080p|4k] [fps] [fast|balanced|high]
//!   screenforge-export project.json picture.png --at seconds

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use screenforge_core::project::Project;
use screenforge_media::Quality;
use screenforge_render::export::{Format, Options, Resolution, export, still};
use serde_json::{Value, json};

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, rest @ ..] = arguments.as_slice() else {
        bail!("usage: screenforge-export project.json output [720p|1080p|4k] [fps] [quality]");
    };
    let project = read_project(Path::new(input))?;
    if let [flag, time] = rest
        && flag == "--at"
    {
        let picture = still(&project, time.parse()?, Resolution::P1080)?;
        std::fs::write(output, picture.png()?)?;
        if !picture.missing.is_empty() {
            eprintln!("not drawn: {}", picture.missing.join(", "));
        }
        println!("{output}: {}x{}", picture.width, picture.height);
        return Ok(());
    }
    let resolution = match rest.first().map(String::as_str) {
        Some("720p") => Resolution::P720,
        Some("4k") => Resolution::P2160,
        _ => Resolution::P1080,
    };
    let options = Options {
        format: Format::of(Path::new(output))
            .context("the output must end in .mp4, .mov, .webm or .gif")?,
        output: PathBuf::from(output),
        resolution,
        fps: rest
            .get(1)
            .map(|fps| fps.parse())
            .transpose()?
            .unwrap_or(60.0),
        quality: match rest.get(2).map(String::as_str) {
            Some("fast") => Quality::Fast,
            Some("high") => Quality::High,
            _ => Quality::Balanced,
        },
        audio: true,
        audio_kbps: 192,
    };
    let report = export(&project, &options, &AtomicBool::new(false), |_, _| {})?;
    println!(
        "{}: {}x{}, {} frames in {:.2} s ({:.0} a second), {} on {}",
        report.output.display(),
        report.width,
        report.height,
        report.frames,
        report.took.as_secs_f64(),
        report.frames as f64 / report.took.as_secs_f64(),
        report.encoder,
        report.gpu
    );
    Ok(())
}

/// A saved project, or one of the export tests' manifests.
fn read_project(path: &Path) -> Result<Project> {
    let mut value: Value = serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )?;
    if let Some(recording) = value.get("recording").cloned() {
        let mut recording = recording;
        let file = recording["filePath"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let full = path.parent().unwrap_or(Path::new("")).join(file);
        recording["filePath"] = json!(full.canonicalize()?.to_string_lossy());
        value["result"] = recording;
        value["name"] = value["id"].clone();
    }
    Ok(serde_json::from_value(value)?)
}
