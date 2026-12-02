//! The log file people attach to bug reports. It stays on this machine.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use screenforge_core::library::timestamp;

/// Past this the log starts over, keeping one before it.
const LIMIT: u64 = 1024 * 1024;

pub struct Log {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl Log {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("screenforge.log");
        let _ = std::fs::create_dir_all(folder);
        Self {
            file: Mutex::new(append(&path)),
            path,
        }
    }

    pub fn info(&self, text: &str) {
        self.write("info", text);
    }

    pub fn error(&self, text: &str) {
        eprintln!("{text}");
        self.write("error", text);
    }

    fn write(&self, level: &str, text: &str) {
        let Ok(mut file) = self.file.lock() else {
            return;
        };
        let full = file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .is_some_and(|found| found.len() > LIMIT);
        if full {
            let _ = std::fs::rename(&self.path, self.path.with_extension("old.log"));
            *file = append(&self.path);
        }
        if let Some(file) = file.as_mut() {
            // One line each, whatever is in it.
            let text = text.replace('\n', "\\n");
            let _ = writeln!(file, "[{}] [{level}] {text}", timestamp());
        }
    }
}

fn append(path: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_a_line_for_each_and_starts_over_when_it_is_long() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::open(dir.path());
        log.info("one");
        log.info("two\nlines");
        let lines = || {
            let text = std::fs::read_to_string(dir.path().join("screenforge.log")).unwrap();
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        assert!(lines()[1].ends_with("[info] two\\nlines"));
        assert_eq!(lines().len(), 2);
        log.info(&"x".repeat(LIMIT as usize));
        log.info("after");
        assert_eq!(lines().len(), 1);
        assert!(dir.path().join("screenforge.old.log").exists());
    }
}
