//! The models: where they come from, where they are kept, and that they are the right ones.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Pinned, so what is downloaded cannot change under the checksums.
const SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Tiny,
    Base,
    Small,
    Medium,
}

pub struct ModelFile {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

impl Model {
    pub const ALL: [Self; 4] = [Self::Tiny, Self::Base, Self::Small, Self::Medium];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Base => "base",
            Self::Small => "small",
            Self::Medium => "medium",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|model| model.name() == name)
    }

    pub fn file(self) -> ModelFile {
        let (name, bytes, sha256) = match self {
            Self::Tiny => (
                "ggml-tiny-q8_0.bin",
                43_537_433,
                "c2085835d3f50733e2ff6e4b41ae8a2b8d8110461e18821b09a15c40c42d1cca",
            ),
            Self::Base => (
                "ggml-base-q8_0.bin",
                81_768_585,
                "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9",
            ),
            Self::Small => (
                "ggml-small-q8_0.bin",
                264_464_607,
                "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f",
            ),
            Self::Medium => (
                "ggml-medium-q8_0.bin",
                823_369_779,
                "42a1ffcbe4167d224232443396968db4d02d4e8e87e213d3ee2e03095dea6502",
            ),
        };
        ModelFile {
            name,
            bytes,
            sha256,
        }
    }

    pub fn path(self, directory: &Path) -> PathBuf {
        directory.join(self.file().name)
    }

    /// Whether it is here, whole. Its contents were checked when it was downloaded.
    pub fn is_here(self, directory: &Path) -> bool {
        self.path(directory)
            .metadata()
            .is_ok_and(|found| found.len() == self.file().bytes)
    }

    /// The model's file, downloaded first if it is not here. `progress` is 0 to 1.
    pub fn fetch(
        self,
        directory: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<PathBuf> {
        let path = self.path(directory);
        if self.is_here(directory) {
            return Ok(path);
        }
        let file = self.file();
        let mut response = agent()
            .get(format!("{SOURCE}/{}", file.name))
            .call()
            .with_context(|| {
                format!("The {} caption model could not be downloaded", self.name())
            })?;
        receive(
            &mut response.body_mut().as_reader(),
            &file,
            &path,
            cancel,
            progress,
        )?;
        Ok(path)
    }
}

/// No time limit on the whole download, which may be large, but one on each step of it.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("screenforge")
        .build()
        .into()
}

/// Writes the download beside its place and moves it there once it proves to be the right file.
fn receive(
    from: &mut dyn Read,
    file: &ModelFile,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let directory = path.parent().context("the model has no folder")?;
    std::fs::create_dir_all(directory)?;
    let part = Part(path.with_extension(format!("{}.part", std::process::id())));
    let mut out = File::create(&part.0)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut done = 0_u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            bail!("Transcription cancelled");
        }
        let count = from
            .read(&mut buffer)
            .context("the caption model's download was cut off")?;
        if count == 0 {
            break;
        }
        done += count as u64;
        if done > file.bytes {
            break;
        }
        hash.update(&buffer[..count]);
        out.write_all(&buffer[..count])?;
        progress(done as f32 / file.bytes as f32);
    }
    let found: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if done != file.bytes || found != file.sha256 {
        bail!("the caption model did not download correctly; try again");
    }
    out.sync_all()?;
    std::fs::rename(&part.0, path)?;
    Ok(())
}

/// A download under way, removed unless it was moved into place.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: ModelFile = ModelFile {
        name: "hello.bin",
        bytes: 5,
        sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    };

    fn receive_from(text: &str, cancelled: bool) -> (tempfile::TempDir, Result<()>) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("models/hello.bin");
        let result = receive(
            &mut text.as_bytes(),
            &HELLO,
            &path,
            &AtomicBool::new(cancelled),
            &mut |_| {},
        );
        (folder, result)
    }

    fn files(folder: &tempfile::TempDir) -> Vec<String> {
        std::fs::read_dir(folder.path().join("models"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn the_right_file_is_kept() {
        let (folder, result) = receive_from("hello", false);
        result.unwrap();
        assert_eq!(files(&folder), ["hello.bin"]);
    }

    #[test]
    fn a_wrong_short_long_or_cancelled_download_leaves_nothing() {
        for (text, cancelled) in [
            ("hellO", false),
            ("hell", false),
            ("hello there", false),
            ("hello", true),
        ] {
            let (folder, result) = receive_from(text, cancelled);
            assert!(result.is_err(), "{text}");
            assert!(files(&folder).is_empty(), "{text}");
        }
    }

    #[test]
    fn every_model_is_found_by_its_name() {
        for model in Model::ALL {
            assert_eq!(Model::parse(model.name()), Some(model));
            assert_eq!(model.file().sha256.len(), 64);
        }
        assert_eq!(Model::parse("huge"), None);
    }
}
