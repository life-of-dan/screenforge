//! The app's settings and style presets, in the files the Electron app of before used.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use crate::library::write_atomic;

/// `settings.json`. Saves read the whole file and write it back, so they run one at a time.
pub struct Settings {
    path: PathBuf,
    saving: Mutex<()>,
}

impl Settings {
    pub fn open(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("settings.json"),
            saving: Mutex::new(()),
        }
    }

    /// The settings as saved, without anything that is not valid: the file can be edited by hand.
    pub fn load(&self) -> Value {
        Value::Object(self.read())
    }

    fn read(&self) -> Map<String, Value> {
        let saved = fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .unwrap_or_default();
        let mut settings = saved.as_object().cloned().unwrap_or_default();
        settings.retain(|name, value| check(name, value).is_some());
        settings.entry("language").or_insert_with(|| json!("en"));
        settings
    }

    /// Changes what `patch` names validly; the rest stays, settings of newer versions too.
    pub fn save(&self, patch: &Value) -> Result<Value> {
        let _one_at_a_time = self.saving.lock().unwrap_or_else(|lock| lock.into_inner());
        let mut settings = self.read();
        for (name, value) in patch.as_object().into_iter().flatten() {
            if let Some(value) = check(name, value) {
                settings.insert(name.clone(), value);
            }
        }
        let settings = Value::Object(settings);
        write(&self.path, &settings)?;
        Ok(settings)
    }
}

/// A setting's value, or None when it is not valid. A "false" must not read as on.
fn check(name: &str, value: &Value) -> Option<Value> {
    match name {
        "language" | "lastSeenVersion" => value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(|text| json!(text)),
        "earlyUpdates" => value.as_bool().map(|on| json!(on)),
        "onboarding" => {
            let completed = value["completed"].as_bool()?;
            // A finished onboarding has nothing to resume.
            Some(if !completed && value["resumeStep"] == "permissions" {
                json!({ "completed": false, "resumeStep": "permissions" })
            } else {
                json!({ "completed": completed })
            })
        }
        _ => Some(value.clone()),
    }
}

/// `presets.json`, a list. What a preset holds is the editor's business.
pub struct Presets {
    path: PathBuf,
    saving: Mutex<()>,
}

impl Presets {
    pub fn open(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("presets.json"),
            saving: Mutex::new(()),
        }
    }

    pub fn list(&self) -> Vec<Value> {
        fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, preset: Value) -> Result<Value> {
        let id = preset["id"].as_str().context("a preset needs an id")?;
        let _one_at_a_time = self.saving.lock().unwrap_or_else(|lock| lock.into_inner());
        let mut all = self.list();
        match all.iter_mut().find(|found| found["id"] == id) {
            Some(found) => *found = preset.clone(),
            None => all.push(preset.clone()),
        }
        write(&self.path, &Value::Array(all))?;
        Ok(preset)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let _one_at_a_time = self.saving.lock().unwrap_or_else(|lock| lock.into_inner());
        let mut all = self.list();
        all.retain(|preset| preset["id"] != id);
        write(&self.path, &Value::Array(all))
    }
}

fn write(path: &Path, value: &Value) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    write_atomic(path, &serde_json::to_vec(value)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_start_with_a_language_and_keep_what_they_do_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::open(dir.path());
        assert_eq!(settings.load(), json!({ "language": "en" }));
        fs::write(
            dir.path().join("settings.json"),
            r#"{"language":"de","earlyUpdates":"false","newer":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(
            settings.load(),
            json!({ "language": "de", "newer": { "a": 1 } })
        );
        let saved = settings
            .save(&json!({ "earlyUpdates": true, "language": 7 }))
            .unwrap();
        assert_eq!(
            saved,
            json!({ "language": "de", "newer": { "a": 1 }, "earlyUpdates": true })
        );
        assert_eq!(settings.load(), saved);
    }

    #[test]
    fn a_damaged_settings_file_is_not_fatal() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{").unwrap();
        assert_eq!(
            Settings::open(dir.path()).load(),
            json!({ "language": "en" })
        );
    }

    #[test]
    fn a_finished_onboarding_has_nothing_to_resume() {
        let record = json!({ "completed": true, "resumeStep": "permissions" });
        assert_eq!(
            check("onboarding", &record),
            Some(json!({ "completed": true }))
        );
        assert_eq!(check("onboarding", &json!({ "completed": 1 })), None);
    }

    #[test]
    fn presets_are_replaced_by_id_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let presets = Presets::open(dir.path());
        assert!(presets.list().is_empty());
        for (id, name) in [("a", "One"), ("b", "Two"), ("a", "Three")] {
            presets.save(json!({ "id": id, "name": name })).unwrap();
        }
        let names: Vec<_> = presets.list().iter().map(|p| p["name"].clone()).collect();
        assert_eq!(names, ["Three", "Two"]);
        presets.delete("a").unwrap();
        assert_eq!(presets.list().len(), 1);
        assert!(presets.save(json!({ "name": "no id" })).is_err());
    }
}
