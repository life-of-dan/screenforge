//! Where Screenforge keeps its files.

use std::path::PathBuf;

/// The data folder: `SCREENFORGE_DATA_DIR`, else `$XDG_CONFIG_HOME/Screenforge`.
///
/// It is the folder the Electron app of before used, so projects carry over.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SCREENFORGE_DATA_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    config_home().join("Screenforge")
}

/// The folder of caption models, within the data folder.
pub const MODELS: &str = "whisper-models";

pub fn models_dir() -> PathBuf {
    data_dir().join(MODELS)
}

fn config_home() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".config")
}
