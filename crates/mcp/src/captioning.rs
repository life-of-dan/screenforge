//! Captions made for Claude.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use screenforge_captions::{Device, Model, Request, transcribe};
use screenforge_core::EditOperation;
use screenforge_core::project::Project;

use crate::server::CaptionModel;

pub struct Heard {
    /// What puts them in the project.
    pub operation: EditOperation,
    pub language: String,
    pub device: String,
}

/// The model to listen with, which must be here unless it may be downloaded.
pub fn model(
    wanted: Option<CaptionModel>,
    models: &Path,
    may_download: bool,
) -> Result<Model, String> {
    let model = match wanted {
        Some(CaptionModel::Tiny) => Model::Tiny,
        Some(CaptionModel::Base) => Model::Base,
        Some(CaptionModel::Small) => Model::Small,
        Some(CaptionModel::Medium) => Model::Medium,
        None => [Model::Small, Model::Base, Model::Medium, Model::Tiny]
            .into_iter()
            .find(|model| model.is_here(models))
            .unwrap_or(Model::Base),
    };
    if !model.is_here(models) && !may_download {
        return Err(format!(
            "the {} model is not here; it is {} MB, so ask the person, then set download",
            model.name(),
            model.file().bytes / 1_000_000
        ));
    }
    Ok(model)
}

pub fn listen(
    project: &Project,
    model: Model,
    language: Option<&str>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<Heard> {
    let result = &project.result;
    let recording = result.audio_path.as_ref().unwrap_or(&result.file_path);
    let request = Request {
        recording: Path::new(recording),
        model,
        language: language.filter(|code| *code != "auto"),
        models,
        device: Device::Gpu,
    };
    let heard = transcribe(&request, cancel, &mut |_, _| {})?;
    let segments = heard
        .captions
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .context("reading the captions")?;
    Ok(Heard {
        operation: EditOperation::SetCaptions {
            segments,
            model: model.name().to_owned(),
            language: heard.language.clone(),
        },
        language: heard.language,
        device: heard.device,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_not_downloaded_without_being_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let refused = model(None, dir.path(), false).unwrap_err();
        assert!(
            refused.contains("base") && refused.contains("81 MB"),
            "{refused}"
        );
        assert_eq!(model(None, dir.path(), true).unwrap(), Model::Base);
        let small = Model::Small;
        let file = std::fs::File::create(small.path(dir.path())).unwrap();
        file.set_len(small.file().bytes).unwrap();
        assert_eq!(model(None, dir.path(), false).unwrap(), Model::Small);
        assert!(model(Some(CaptionModel::Tiny), dir.path(), false).is_err());
    }
}
