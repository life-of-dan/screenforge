//! The projects on disk.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::edit::{EditOperation, apply_edits};
use crate::project::Project;

/// How many earlier versions of a project are kept.
const KEPT_BACKUPS: usize = 20;

/// Files only a build with telemetry wrote.
const TELEMETRY_FILES: &[&str] = &["analytics-id.txt", "feature-flags.json"];

pub struct Library {
    data_dir: PathBuf,
}

/// What a list of projects shows about one.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub saved_at: String,
    pub duration: f64,
}

/// What came of an edit.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Edited {
    /// The project's new one.
    pub revision: String,
    pub duration: f64,
    /// What each operation did.
    pub done: Vec<String>,
}

impl Library {
    pub fn open(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn projects_dir(&self) -> PathBuf {
        self.data_dir.join("projects")
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        // An id becomes a file name, so it must not be able to name another folder.
        let safe = !id.is_empty()
            && id.len() <= 128
            && !id.starts_with('.')
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !safe {
            bail!("\"{id}\" is not a project id");
        }
        Ok(self.projects_dir().join(format!("{id}.json")))
    }

    /// Every project, newest first. Files that are not projects are left out.
    pub fn list(&self) -> Result<Vec<ProjectSummary>> {
        let dir = self.projects_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).with_context(|| format!("reading {}", dir.display())),
        };
        let mut projects: Vec<_> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .filter_map(|entry| {
                let project: Project =
                    serde_json::from_slice(&fs::read(entry.path()).ok()?).ok()?;
                Some(ProjectSummary {
                    saved_at: saved_at(&project),
                    duration: project.timeline_duration(),
                    id: project.id,
                    name: project.name,
                })
            })
            .collect();
        projects.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
        Ok(projects)
    }

    pub fn load(&self, id: &str) -> Result<Project> {
        let path = self.path(id)?;
        let bytes = fs::read(&path).with_context(|| format!("there is no project \"{id}\""))?;
        serde_json::from_slice(&bytes).with_context(|| format!("{} is damaged", path.display()))
    }

    /// Which version of a project is on disk: it changes with every save.
    pub fn revision(&self, id: &str) -> Result<String> {
        Ok(saved_at(&self.load(id)?))
    }

    /// Saves an edit of the version `expected` names, keeping that version as a backup.
    ///
    /// Fails when the project was saved by someone else since, so no one's work is overwritten.
    pub fn save_edit(&self, project: &mut Project, expected: &str) -> Result<String> {
        let path = self.path(&project.id)?;
        let current = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let on_disk: Project = serde_json::from_slice(&current)?;
        let found = saved_at(&on_disk);
        if found != expected {
            bail!(
                "the project was saved again since you read it (now revision {found}, you had \
                 {expected}); read it again and redo the edit"
            );
        }
        self.back_up(&project.id, &current)?;
        let mut now = timestamp();
        if now <= found {
            // Two saves within a millisecond must still be two revisions.
            now = format!("{}.{}", found.trim_end_matches('Z'), "1Z");
        }
        project.extra.insert("savedAt".into(), json!(now));
        write_atomic(&path, &serde_json::to_vec(project)?)?;
        Ok(now)
    }

    /// Makes edits of the version `revision` names.
    pub fn edit(&self, id: &str, revision: &str, operations: &[EditOperation]) -> Result<Edited> {
        let mut project = self.load(id)?;
        let done = apply_edits(&mut project, operations)?;
        Ok(Edited {
            revision: self.save_edit(&mut project, revision)?,
            duration: project.timeline_duration(),
            done,
        })
    }

    /// Every project as it is on disk, newest first. Files that are not projects are left out.
    pub fn all(&self) -> Result<Vec<Value>> {
        let entries = match fs::read_dir(self.projects_dir()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("reading the projects"),
        };
        let mut projects: Vec<Value> = entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| serde_json::from_slice(&fs::read(path).ok()?).ok())
            .filter(|project: &Value| project["id"].is_string() && project["result"].is_object())
            .collect();
        let when = |project: &Value| project["savedAt"].as_str().unwrap_or_default().to_owned();
        projects.sort_by_key(|project| std::cmp::Reverse(when(project)));
        Ok(projects)
    }

    /// Saves a project as the editor has it, with copies of its recordings. Returns it with where
    /// they are now.
    pub fn save(&self, mut project: Value) -> Result<Value> {
        let id = project["id"]
            .as_str()
            .context("a project needs an id")?
            .to_owned();
        let path = self.path(&id)?;
        let assets = self.projects_dir().join("assets");
        fs::create_dir_all(&assets)?;
        for (key, suffix) in ASSETS {
            let source = project["result"][key].as_str().map(PathBuf::from);
            let kept = match source {
                Some(source) => Some(keep(&assets, &format!("{id}{suffix}"), &source)?),
                None => {
                    remove_others(&assets, &format!("{id}{suffix}"), None);
                    None
                }
            };
            if let Some(kept) = kept {
                project["result"][key] = json!(kept);
            }
        }
        write_atomic(&path, &serde_json::to_vec(&project)?)?;
        Ok(project)
    }

    /// Deletes a project, its recordings and its earlier versions.
    pub fn delete(&self, id: &str) -> Result<()> {
        let path = self.path(id)?;
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("deleting {}", path.display()));
            }
            _ => {}
        }
        let assets = self.projects_dir().join("assets");
        for (_, suffix) in ASSETS {
            remove_others(&assets, &format!("{id}{suffix}"), None);
        }
        for backup in self.backups(id)? {
            let _ = fs::remove_file(backup);
        }
        let _ = fs::remove_dir(self.backup_dir(id));
        Ok(())
    }

    fn backup_dir(&self, id: &str) -> PathBuf {
        self.projects_dir().join("backups").join(id)
    }

    fn back_up(&self, id: &str, bytes: &[u8]) -> Result<()> {
        let dir = self.backup_dir(id);
        fs::create_dir_all(&dir)?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        write_atomic(&dir.join(format!("{nanos:024}.json")), bytes)?;
        let mut kept = self.backups(id)?;
        while kept.len() > KEPT_BACKUPS {
            fs::remove_file(kept.remove(0))?;
        }
        Ok(())
    }

    /// Earlier versions of a project, oldest first.
    fn backups(&self, id: &str) -> Result<Vec<PathBuf>> {
        let Ok(entries) = fs::read_dir(self.backup_dir(id)) else {
            return Ok(Vec::new());
        };
        let mut paths: Vec<_> = entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        paths.sort();
        Ok(paths)
    }

    /// Puts the version before the last edit back. Returns its new revision.
    pub fn undo_edit(&self, id: &str) -> Result<String> {
        let path = self.path(id)?;
        let Some(backup) = self.backups(id)?.pop() else {
            bail!("there is no earlier version of \"{id}\"");
        };
        let mut project: Project = serde_json::from_slice(&fs::read(&backup)?)?;
        let now = timestamp();
        project.extra.insert("savedAt".into(), json!(now));
        write_atomic(&path, &serde_json::to_vec(&project)?)?;
        fs::remove_file(backup)?;
        Ok(now)
    }

    /// Removes the anonymous id and remote flags that builds with telemetry left behind.
    pub fn remove_telemetry_files(&self) -> usize {
        TELEMETRY_FILES
            .iter()
            .filter(|name| fs::remove_file(self.data_dir.join(name)).is_ok())
            .count()
    }
}

/// Where a project names its recordings, and what their copies' names add to its id.
const ASSETS: [(&str, &str); 3] = [
    ("filePath", ""),
    ("audioPath", "-audio"),
    ("cameraPath", "-camera"),
];

/// Copies a recording into the library, in place of earlier ones, unless it is there already.
fn keep(assets: &Path, stem: &str, source: &Path) -> Result<PathBuf> {
    let extension = source
        .extension()
        .map_or_else(|| "webm".into(), |ext| ext.to_string_lossy().into_owned());
    let name = format!("{stem}.{extension}");
    let kept = assets.join(&name);
    if source != kept {
        // Whole or not at all: an interrupted copy must not pass for the recording.
        let partial = assets.join(format!(".{name}.{}.tmp", std::process::id()));
        let copied = match link(assets, source, &partial) {
            true => Ok(()),
            false => fs::copy(source, &partial).map(drop),
        };
        copied
            .and_then(|()| fs::rename(&partial, &kept))
            .inspect_err(|_| {
                let _ = fs::remove_file(&partial);
            })
            .with_context(|| format!("copying {}", source.display()))?;
    }
    remove_others(assets, stem, Some(&name));
    Ok(kept)
}

/// Gives one of the app's own recordings a second name, which takes neither time nor room. What
/// others keep elsewhere is theirs to change, so that is copied.
fn link(assets: &Path, source: &Path, name: &Path) -> bool {
    let own = assets
        .ancestors()
        .nth(2)
        .zip(source.parent())
        .is_some_and(|(data, folder)| folder == data.join("recordings"));
    let _ = fs::remove_file(name);
    own && fs::hard_link(source, name).is_ok()
}

/// Removes the copies of a recording but the one to keep.
fn remove_others(assets: &Path, stem: &str, keep: Option<&str>) {
    let Ok(entries) = fs::read_dir(assets) else {
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        // The id itself may have dots in it: "a" must not match the files of "a.b".
        let is_one = name
            .rsplit_once('.')
            .is_some_and(|(found, _)| found == stem);
        if is_one && Some(name.as_str()) != keep {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn saved_at(project: &Project) -> String {
    project
        .extra
        .get("savedAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Writes a whole file or leaves the old one: a crash never leaves half a project.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("a file needs a folder")?;
    let name = path
        .file_name()
        .context("a file needs a name")?
        .to_string_lossy();
    let temporary = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let mut file =
        fs::File::create(&temporary).with_context(|| format!("writing {}", temporary.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    Ok(())
}

/// Now, as JavaScript's `Date.toISOString()` writes it: the editor sorts by it.
pub fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (days, seconds) = (now.as_secs() / 86_400, now.as_secs() % 86_400);
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        now.subsec_millis()
    )
}

/// Days since 1970 as a date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("projects")).unwrap();
        let project = json!({
            "id": "p1", "name": "One", "result": { "filePath": "/a.mp4", "duration": 4.0 },
            "savedAt": "2026-01-01T00:00:00.000Z", "frame": { "new": true }
        });
        fs::write(dir.path().join("projects/p1.json"), project.to_string()).unwrap();
        fs::write(dir.path().join("projects/broken.json"), "{").unwrap();
        let library = Library::open(dir.path());
        (dir, library)
    }

    #[test]
    fn lists_readable_projects() {
        let (_dir, library) = library();
        let list = library.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].id.as_str(), list[0].duration), ("p1", 4.0));
        assert!(Library::open("/nonexistent").list().unwrap().is_empty());
    }

    #[test]
    fn an_id_cannot_leave_the_folder() {
        let (_dir, library) = library();
        for id in ["../p1", "a/b", "", ".hidden", "/etc/passwd"] {
            assert!(library.load(id).is_err(), "{id}");
        }
    }

    #[test]
    fn a_stale_edit_is_refused() {
        let (_dir, library) = library();
        let mut project = library.load("p1").unwrap();
        let first = library
            .save_edit(&mut project, "2026-01-01T00:00:00.000Z")
            .unwrap();
        assert_ne!(first, "2026-01-01T00:00:00.000Z");
        let error = library
            .save_edit(&mut project, "2026-01-01T00:00:00.000Z")
            .unwrap_err();
        assert!(error.to_string().contains("saved again"));
    }

    #[test]
    fn undo_steps_back_through_edits() {
        let (_dir, library) = library();
        let mut revision = library.revision("p1").unwrap();
        for name in ["Two", "Three"] {
            let mut project = library.load("p1").unwrap();
            project.name = name.into();
            revision = library.save_edit(&mut project, &revision).unwrap();
        }
        library.undo_edit("p1").unwrap();
        assert_eq!(library.load("p1").unwrap().name, "Two");
        library.undo_edit("p1").unwrap();
        let first = library.load("p1").unwrap();
        assert_eq!(first.name, "One");
        assert_eq!(first.extra["frame"]["new"], true);
        assert!(library.undo_edit("p1").is_err());
        // Backups are not projects.
        assert_eq!(library.list().unwrap().len(), 1);
    }

    #[test]
    fn keeps_a_limited_number_of_backups() {
        let (_dir, library) = library();
        for _ in 0..KEPT_BACKUPS + 5 {
            library.back_up("p1", b"{}").unwrap();
        }
        assert_eq!(library.backups("p1").unwrap().len(), KEPT_BACKUPS);
    }

    #[test]
    fn saving_copies_the_recordings_and_replaces_earlier_copies() {
        let (dir, library) = library();
        let file = |name: &str, text: &str| {
            let path = dir.path().join(name);
            fs::write(&path, text).unwrap();
            path
        };
        let assets = dir.path().join("projects/assets");
        let names = || {
            let mut names: Vec<_> = fs::read_dir(&assets)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let saved = library
            .save(json!({
                "id": "p2", "savedAt": "2026-02-01T00:00:00.000Z", "new": { "kept": true },
                "result": {
                    "filePath": file("one.webm", "1"), "audioPath": file("mic.wav", "a"),
                    "duration": 1.0
                }
            }))
            .unwrap();
        assert_eq!(saved["result"]["filePath"], json!(assets.join("p2.webm")));
        assert_eq!(saved["new"]["kept"], true);
        assert_eq!(names(), ["p2-audio.wav", "p2.webm"]);

        // Saved again as it came back, then with another recording and no microphone.
        assert_eq!(library.save(saved.clone()).unwrap(), saved);
        let mut next = saved;
        next["result"] = json!({ "filePath": file("two.mp4", "2"), "duration": 1.0 });
        library.save(next).unwrap();
        assert_eq!(names(), ["p2.mp4"]);
        assert_eq!(fs::read_to_string(assets.join("p2.mp4")).unwrap(), "2");

        let all = library.all().unwrap();
        assert_eq!((all.len(), &all[0]["id"]), (2, &json!("p2")));

        library.delete("p2").unwrap();
        library.delete("p2").unwrap();
        assert!(names().is_empty());
        assert_eq!(library.all().unwrap().len(), 1);
    }

    #[test]
    fn a_recording_that_is_gone_fails_the_save_and_keeps_the_old_project() {
        let (dir, library) = library();
        let gone = json!({
            "id": "p1", "name": "Changed", "savedAt": "2026-03-01T00:00:00.000Z",
            "result": { "filePath": "/nonexistent/a.mp4", "duration": 1.0 }
        });
        assert!(library.save(gone).is_err());
        assert_eq!(library.load("p1").unwrap().name, "One");
        let left = fs::read_dir(dir.path().join("projects/assets")).unwrap();
        assert_eq!(left.count(), 0);
    }

    #[test]
    fn one_projects_files_are_not_anothers() {
        let (dir, library) = library();
        let source = dir.path().join("a.webm");
        fs::write(&source, "x").unwrap();
        for id in ["a", "a.b"] {
            let result = json!({ "filePath": source, "duration": 1.0 });
            library
                .save(json!({ "id": id, "savedAt": "", "result": result }))
                .unwrap();
        }
        library.delete("a").unwrap();
        assert!(dir.path().join("projects/assets/a.b.webm").exists());
    }

    #[test]
    fn telemetry_files_are_removed() {
        let (dir, library) = library();
        fs::write(dir.path().join("analytics-id.txt"), "id").unwrap();
        assert_eq!(library.remove_telemetry_files(), 1);
        assert!(!dir.path().join("analytics-id.txt").exists());
    }

    #[test]
    fn dates_match_javascript() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_787), (2026, 11, 30));
        assert_eq!(timestamp().len(), "2026-01-01T00:00:00.000Z".len());
    }

    #[test]
    fn the_apps_own_recordings_are_kept_without_copying() {
        use std::os::unix::fs::MetadataExt;
        let data = tempfile::tempdir().unwrap();
        let assets = data.path().join("projects/assets");
        let recordings = data.path().join("recordings");
        for folder in [&assets, &recordings] {
            fs::create_dir_all(folder).unwrap();
        }
        let links = |source: &Path, stem: &str| {
            fs::write(source, "video").unwrap();
            let kept = keep(&assets, stem, source).unwrap();
            assert_eq!(fs::read(&kept).unwrap(), b"video");
            fs::metadata(kept).unwrap().nlink()
        };
        assert_eq!(links(&recordings.join("a.mp4"), "a"), 2);
        assert_eq!(links(&data.path().join("b.mp4"), "b"), 1);
    }
}
