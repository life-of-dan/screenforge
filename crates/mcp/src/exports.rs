//! Exports running in the background, so a long one does not hold up the conversation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use screenforge_core::project::Project;
use screenforge_core::threads::{self, Role};
use screenforge_render::export::{Options, check, export};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Exports {
    jobs: Mutex<HashMap<u64, Arc<Job>>>,
    last: AtomicU64,
}

struct Job {
    output: PathBuf,
    cancel: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
    /// Set once it ended: what it made, or why not.
    ended: Mutex<Option<Result<Value, String>>>,
}

/// Where an export may go: a new MP4 in a folder that exists.
pub fn checked_output(path: &str) -> Result<PathBuf> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        bail!("the output path must be absolute");
    }
    if path
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("mp4"))
    {
        bail!("the output must end in .mp4");
    }
    if !path.parent().is_some_and(Path::is_dir) {
        bail!("the folder of {} does not exist", path.display());
    }
    if path.symlink_metadata().is_ok() {
        bail!("{} already exists; exports never overwrite", path.display());
    }
    Ok(path)
}

impl Exports {
    /// Starts one and returns its number.
    pub fn start(&self, project: Project, options: Options) -> Result<u64> {
        check(&project)?;
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| anyhow::anyhow!("an export crashed"))?;
        // The GPU's encoder is one queue: a second export would only slow the first.
        if jobs
            .values()
            .any(|job| job.ended.lock().is_ok_and(|ended| ended.is_none()))
        {
            bail!("an export is still running; wait for it or cancel it");
        }
        let job = Arc::new(Job {
            output: options.output.clone(),
            cancel: AtomicBool::new(false),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            ended: Mutex::new(None),
        });
        let running = Arc::clone(&job);
        threads::spawn("sf-export", Role::Pipeline, move || {
            let result = export(&project, &options, &running.cancel, |done, total| {
                running.done.store(done, Ordering::Relaxed);
                running.total.store(total, Ordering::Relaxed);
            });
            let summary = result
                .map(|report| {
                    json!({
                        "file": report.output,
                        "width": report.width,
                        "height": report.height,
                        "frames": report.frames,
                        "seconds_taken": (report.took.as_secs_f64() * 10.0).round() / 10.0,
                        "encoder": report.encoder,
                    })
                })
                .map_err(|error| format!("{error:#}"));
            if let Ok(mut ended) = running.ended.lock() {
                *ended = Some(summary);
            }
        })
        .context("the export could not be started")?;
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        jobs.insert(id, job);
        Ok(id)
    }

    fn job(&self, id: u64) -> Result<Arc<Job>> {
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| anyhow::anyhow!("an export crashed"))?;
        jobs.get(&id)
            .cloned()
            .with_context(|| format!("there is no export {id}"))
    }

    pub fn status(&self, id: u64) -> Result<Value> {
        let job = self.job(id)?;
        let ended = job
            .ended
            .lock()
            .map_err(|_| anyhow::anyhow!("the export crashed"))?;
        Ok(match &*ended {
            Some(Ok(summary)) => json!({ "state": "finished", "result": summary }),
            Some(Err(error)) => json!({ "state": "failed", "error": error }),
            None => json!({
                "state": "running",
                "file": job.output,
                "frames_done": job.done.load(Ordering::Relaxed),
                "frames": job.total.load(Ordering::Relaxed),
            }),
        })
    }

    pub fn cancel(&self, id: u64) -> Result<()> {
        self.job(id)?.cancel.store(true, Ordering::Relaxed);
        Ok(())
    }
}

impl Drop for Exports {
    /// The server ends with the conversation: no half-made export may outlive it.
    fn drop(&mut self) {
        if let Ok(jobs) = self.jobs.lock() {
            for job in jobs.values() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline
                && jobs
                    .values()
                    .any(|job| job.ended.lock().is_ok_and(|ended| ended.is_none()))
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_only_make_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        assert!(checked_output(&path("new.mp4")).is_ok());
        std::fs::write(dir.path().join("old.mp4"), "").unwrap();
        assert!(
            checked_output(&path("old.mp4"))
                .unwrap_err()
                .to_string()
                .contains("overwrite")
        );
        assert!(checked_output(&path("notes.txt")).is_err());
        assert!(checked_output(&path("missing/new.mp4")).is_err());
        assert!(checked_output("relative.mp4").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/passwd", dir.path().join("link.mp4")).unwrap();
            assert!(checked_output(&path("link.mp4")).is_err());
        }
    }

    #[test]
    fn unknown_exports_are_errors() {
        let exports = Exports::default();
        assert!(exports.status(1).is_err());
        assert!(exports.cancel(1).is_err());
    }
}
