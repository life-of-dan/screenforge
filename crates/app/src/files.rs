//! Files that come in and go out: imports, music, screenshots.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use screenforge_core::library::timestamp;
use screenforge_media::Ffmpeg;
use serde_json::{Value, json};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::call::Call;
use crate::router::Context;
use crate::state::lock;

const VIDEOS: &[&str] = &["mp4", "mov", "webm", "avi", "mkv", "m4v"];
const SOUNDS: &[&str] = &["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac"];

/// A video the user picks, copied in as a recording.
pub fn import(context: &Context, _call: &Call) -> Result<Value> {
    let mut dialog = context
        .app
        .dialog()
        .file()
        .set_title("Import Video")
        .add_filter("Video", VIDEOS);
    if let Some(folder) = lock(&context.state.last_folder).as_ref() {
        dialog = dialog.set_directory(folder);
    }
    let Some(picked) = dialog.blocking_pick_file() else {
        return Ok(Value::Null);
    };
    let source = picked.into_path().map_err(|error| anyhow!("{error}"))?;
    *lock(&context.state.last_folder) = source.parent().map(Path::to_owned);
    import_from(&source, &context.state.library.data_dir().join("imports"))
}

pub fn import_from(source: &Path, imports: &Path) -> Result<Value> {
    let probe = Ffmpeg::find()?.probe(source)?;
    let duration = probe
        .duration
        .context("Could not determine video duration from file")?;
    fs::create_dir_all(imports)?;
    let extension = source.extension().map_or_else(
        || "mp4".into(),
        |ext| ext.to_string_lossy().to_ascii_lowercase(),
    );
    let copy = imports.join(format!("import-{}.{extension}", unique()?));
    fs::copy(source, &copy).with_context(|| format!("copying {}", source.display()))?;
    Ok(json!({
        "filePath": copy,
        "mouseData": [],
        "duration": duration,
        "startTime": milliseconds(),
        "recordingArea": { "x": 0, "y": 0, "width": probe.width, "height": probe.height },
        "hasEmbeddedAudio": probe.has_audio,
        "isImported": true,
    }))
}

/// Music for a project: a file's path, or its bytes and name.
pub fn save_music(context: &Context, call: &Call) -> Result<Value> {
    let project: String = call.get(1)?;
    let name: PathBuf = if call.is_bytes(0) {
        call.get(2)?
    } else {
        call.get(0)?
    };
    let extension = name
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .filter(|ext| SOUNDS.contains(&ext.as_str()))
        .context("that is not a sound file")?;
    if project.is_empty() || project.contains(['/', '\\']) || project.starts_with('.') {
        bail!("\"{project}\" is not a project id");
    }
    let folder = context
        .state
        .library
        .projects_dir()
        .join(project)
        .join("music");
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("music-{}.{extension}", milliseconds()));
    if call.is_bytes(0) {
        fs::write(&path, call.bytes(0)?)?;
    } else {
        fs::copy(&name, &path)?;
    }
    let duration = Ffmpeg::find()?.duration(&path)?.unwrap_or(0.0);
    Ok(json!({ "filePath": path, "duration": duration }))
}

fn png(bytes: &[u8]) -> Result<&[u8]> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        bail!("Not a PNG image");
    }
    Ok(bytes)
}

pub fn save_screenshot(context: &Context, call: &Call) -> Result<Value> {
    let image = png(call.bytes(0)?)?;
    let folder = context.app.path().picture_dir()?.join("Screenforge");
    Ok(json!(save_new(&folder, image)?))
}

/// Saves beside what is there: two saves in a second must not overwrite each other.
fn save_new(folder: &Path, image: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let now = timestamp().replace([':', '.'], "-");
    let now = now.get(..19).unwrap_or(&now);
    for attempt in 0.. {
        let suffix = match attempt {
            0 => String::new(),
            attempt => format!("-{attempt}"),
        };
        let path = folder.join(format!("screenshot-{now}{suffix}.png"));
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(image)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(error).with_context(|| format!("writing {}", path.display()));
            }
        }
    }
    unreachable!("the names ran out")
}

pub fn copy_screenshot(_context: &Context, call: &Call) -> Result<Value> {
    png(call.bytes(0)?)?;
    bail!("Copying pictures is not in the Rust app yet; save it instead")
}

pub fn with_extension(name: &str, extension: &str) -> String {
    let dotted = format!(".{extension}");
    if name.to_ascii_lowercase().ends_with(&dotted) {
        name.to_owned()
    } else {
        format!("{name}{dotted}")
    }
}

/// A picked path, which need not end as its kind does.
pub fn ending_in(path: PathBuf, extension: &str) -> PathBuf {
    let matches = path
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if matches {
        return path;
    }
    let mut whole = path.into_os_string();
    whole.push(format!(".{extension}"));
    whole.into()
}

fn milliseconds() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_millis())
}

fn unique() -> Result<String> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|error| anyhow!("no randomness: {error}"))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshots_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Screenforge");
        let first = save_new(&folder, b"1").unwrap();
        let second = save_new(&folder, b"2").unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read(first).unwrap(), b"1");
    }

    #[test]
    fn names_get_the_extension_they_lack() {
        assert_eq!(with_extension("a", "srt"), "a.srt");
        assert_eq!(with_extension("a.SRT", "srt"), "a.SRT");
        assert_eq!(ending_in("/a/b.c".into(), "mp4"), Path::new("/a/b.c.mp4"));
        assert_eq!(ending_in("/a/b.MP4".into(), "mp4"), Path::new("/a/b.MP4"));
    }

    #[test]
    fn only_pictures_are_taken_for_pictures() {
        assert!(png(b"\x89PNG\r\n\x1a\nrest").is_ok());
        assert!(png(b"GIF89a").is_err());
    }
}
